use crate::timers::sleep;
use futures_lite::future::or;
use log::error;
use nusb::transfer::{
    Buffer, BulkOrInterrupt, Completion, Direction, EndpointDirection, TransferError,
};
use crate::sim::SimInterface;
use crate::usb::{Interface, UsbError};
use nusb::Endpoint;
use std::marker::PhantomData;
use web_time::Duration;

// Ok, this is a wrapper around Interface where we can keep and manage the lifecycle
//
// Lantern Audio change: an endpoint is either a real nusb endpoint (unchanged
// from upstream) or one on a simulated device (see `crate::sim`).
pub(crate) struct EndpointHandle<EpType, Dir> {
    inner: Inner<EpType, Dir>,
}

enum Inner<EpType, Dir> {
    Real {
        interface: nusb::Interface,
        address: u8,

        // None would be transient if a transfer in normal operation we'd have something here,
        // in wasm this may become None if a transfer is cancelled
        endpoint: Option<Endpoint<EpType, Dir>>,
    },
    Sim {
        interface: SimInterface,
        _kind: PhantomData<(EpType, Dir)>,
    },
}

impl<EpType, Dir> EndpointHandle<EpType, Dir>
where
    EpType: BulkOrInterrupt,
    Dir: EndpointDirection,
{
    pub(crate) fn new(interface: Interface, address: u8) -> Result<Self, UsbError> {
        let inner = match interface {
            Interface::Real(interface) => {
                // While we strictly don't need to open the endpoint here (it'll open on first use), this
                // allows us to immediately report to the caller if the endpoint is unusable.
                let endpoint = interface.endpoint::<EpType, Dir>(address)?;
                Inner::Real {
                    interface,
                    address,
                    endpoint: Some(endpoint),
                }
            }
            Interface::Sim(interface) => {
                interface.endpoint(address)?;
                Inner::Sim {
                    interface,
                    _kind: PhantomData,
                }
            }
        };
        Ok(Self { inner })
    }

    fn real_mut(
        interface: &nusb::Interface,
        address: u8,
        endpoint: &mut Option<Endpoint<EpType, Dir>>,
    ) -> Result<(), nusb::Error> {
        if endpoint.is_none() {
            *endpoint = Some(interface.endpoint::<EpType, Dir>(address)?);
        }
        Ok(())
    }

    /// The largest packet this endpoint takes.
    pub(crate) fn max_packet_size(&mut self) -> Result<usize, UsbError> {
        match &mut self.inner {
            Inner::Real {
                interface,
                address,
                endpoint,
            } => {
                Self::real_mut(interface, *address, endpoint)?;
                Ok(endpoint.as_ref().expect("Endpoint should be set").max_packet_size())
            }
            Inner::Sim { interface, .. } => Ok(interface.max_packet_size()),
        }
    }

    // Forcibly drop the endpoint, it'll be recreated on next use. Note this is only currently
    // used in wasm, but is available for other cases if needed.
    #[allow(unused)]
    pub(crate) fn drop_endpoint(&mut self) {
        if let Inner::Real { endpoint, .. } = &mut self.inner {
            *endpoint = None;
        }
    }
}

/// A simulated transfer: same guard, same single stall retry as a real one.
async fn sim_transfer(interface: &SimInterface, dir: Direction, buf: Vec<u8>, timeout: Duration) -> Completion {
    for attempt in 0..=1 {
        let result = match dir {
            Direction::Out => interface.send(&buf).map(|_| Vec::new()),
            Direction::In => interface.read(buf.capacity(), timeout).await,
        };
        match result {
            Err(TransferError::Stall) if attempt == 0 => continue,
            Err(e) => {
                return Completion {
                    buffer: Buffer::new(0),
                    status: Err(e),
                    actual_len: 0,
                };
            }
            Ok(data) => {
                let actual_len = if dir == Direction::Out { buf.len() } else { data.len() };
                return Completion {
                    buffer: Buffer::from(data),
                    status: Ok(()),
                    actual_len,
                };
            }
        }
    }
    unreachable!("Transfer loop exited without completing, this should never happen!");
}

/// This is basically a drop-in replacement for nusb::transfer::transfer_with_timeout designed
/// to be run in a non-blocking async environment. For now, it's functionally identical, but
/// that may end up changing depending on internal use cases :D
pub(crate) async fn transfer_with_timeout<EpType, Dir>(
    endpoint: &mut EndpointHandle<EpType, Dir>,
    buf: Vec<u8>,
    timeout: Duration,
) -> Completion
where
    EpType: BulkOrInterrupt,
    Dir: EndpointDirection,
{
    // Lantern Audio change: every outgoing packet passes the guard first, so
    // nothing we don't recognise (firmware commands included) is ever sent.
    if Dir::DIR == Direction::Out && crate::guard::check(&buf).is_err() {
        return Completion {
            buffer: Buffer::new(0),
            status: Err(TransferError::InvalidArgument),
            actual_len: 0,
        };
    }

    let (interface, address, endpoint) = match &mut endpoint.inner {
        Inner::Sim { interface, .. } => return sim_transfer(interface, Dir::DIR, buf, timeout).await,
        Inner::Real {
            interface,
            address,
            endpoint,
        } => (interface, *address, endpoint),
    };

    // Match on the direction, as creating a Buffer from a Vec doesn't account for capacity
    let mut buffer = match Dir::DIR {
        // We clone this before we send it, Buffer will consume and modify it.
        Direction::Out => Buffer::from(buf.clone()),
        Direction::In => Buffer::new(buf.capacity()),
    };

    // We'll only retry this once, so we can stall clear
    for attempt in 0..=1 {
        let ep = match EndpointHandle::<EpType, Dir>::real_mut(interface, address, endpoint) {
            Ok(()) => endpoint.as_mut().expect("Endpoint should be set"),
            Err(_) => {
            // We can't get or open the endpoint. Report it the same was as it would if the
            // endpoint went missing mis-stream.
                return Completion {
                    buffer,
                    status: Err(TransferError::Disconnected),
                    actual_len: 0,
                };
            }
        };

        ep.submit(buffer);

        // Race the transfer with the timeout, whichever completes first wins.
        let outcome = or(async { Some(ep.next_complete().await) }, async {
            sleep(timeout).await;
            None
        })
        .await;

        let completion = match outcome {
            Some(completion) => completion,
            None => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    ep.cancel_all();
                    ep.next_complete().await
                }

                #[cfg(target_arch = "wasm32")]
                {
                    *endpoint = None;

                    Completion {
                        buffer: Buffer::new(0),
                        status: Err(TransferError::Cancelled),
                        actual_len: 0,
                    }
                }
            }
        };

        match completion.status {
            // Have we stalled on our first try? If so, clear and retry.
            Err(TransferError::Stall) if attempt == 0 => {
                if let Some(ep) = endpoint.as_mut() {
                    #[cfg(feature = "async")]
                    let cleared = {
                        #[cfg(not(target_arch = "wasm32"))]
                        ep.cancel_all();
                        ep.clear_halt().await
                    };
                    #[cfg(not(feature = "async"))]
                    let cleared = {
                        use nusb::MaybeFuture;
                        ep.cancel_all();
                        ep.clear_halt().wait()
                    };
                    if let Err(e) = cleared {
                        error!("Failed to clear endpoint halt state: {}", e);
                        return completion;
                    }
                }

                // Create a fresh buffer in case the original has been modified
                buffer = match Dir::DIR {
                    // We clone this before we send it, Buffer will consume and modify it.
                    Direction::Out => Buffer::from(buf.clone()),
                    Direction::In => Buffer::new(buf.capacity()),
                };
                continue;
            }

            _ => return completion,
        }
    }

    unreachable!("Transfer loop exited without completing, this should never happen!");
}

/// Same as transfer_with_timeout, but returns a Result<Buffer, TransferError> instead of a
/// Completion. This is useful for when you want to handle the error case separately from the
/// success case, and you don't want to have to deal with the Completion type.
pub(crate) async fn transfer<EpType, Dir>(
    endpoint: &mut EndpointHandle<EpType, Dir>,
    buf: Vec<u8>,
    timeout: Duration,
) -> Result<Buffer, TransferError>
where
    EpType: BulkOrInterrupt,
    Dir: EndpointDirection,
{
    transfer_with_timeout(endpoint, buf, timeout)
        .await
        .into_result()
}
