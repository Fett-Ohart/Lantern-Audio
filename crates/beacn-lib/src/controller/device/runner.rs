use crate::common::BeacnDeviceHandle;
use crate::controller::ButtonState::{Press, Release};
use crate::controller::device::messenger::Messenger;
use crate::controller::messages::Message;
use crate::controller::{BeacnControlDevice, Buttons, ControlThreadSender, Dials, Interactions};
use crate::sealed::Sealed;
use crate::timers::{Ticker, Timer, sleep};
use crate::transfer::{EndpointHandle, transfer};
use crate::version::VersionNumber;
use byteorder::{BigEndian, ByteOrder};
use flume::{Receiver, Sender};
use futures_lite::future::{or, poll_once};
use futures_lite::stream::{self, Stream, StreamExt};
use log::{debug, error, warn};
use nusb::transfer::{In, Interrupt, TransferError};
use std::future::pending;
use std::pin::Pin;
use std::sync::Weak;
use strum::IntoEnumIterator;
use web_time::{Duration, Instant};

// Default Display 'Active' and 'Dimmed' brightness, and the default dim time
static DISPLAY_DEFAULT_FULL_BRIGHTNESS: u8 = 40;
static DISPLAY_DIM_BRIGHTNESS: u8 = 1;
static DISPLAY_DIM_TIME: u64 = 180;

// Default button brightness
static BUTTONS_DEFAULT_BRIGHTNESS: u8 = 8;

// Internal Event Manager
enum Event {
    Command(Result<ControlThreadSender, flume::RecvError>),
    DimTimeout,
    Input([u8; 64]),
    InputEnded,
    Poll,
    ProcessInputs([u8; 64]),
}

#[cfg(target_arch = "wasm32")]
type NotifyType = Pin<Box<dyn Stream<Item = [u8; 64]>>>;

#[cfg(not(target_arch = "wasm32"))]
type NotifyType = Pin<Box<dyn Stream<Item = [u8; 64]> + Send>>;

// Sends an image while also checking whether we've hit a poll point between chunks and handling
// it if we have.
#[allow(clippy::too_many_arguments)]
async fn send_image_with_interrupts(
    messenger: &mut Messenger,
    x: u32,
    y: u32,
    img: &[u8],
    notify_reads: &mut NotifyType,
    polled_in_ep: &mut Option<EndpointHandle<Interrupt, In>>,
    poll_tick: &mut PollTick,
    event_tx: &Sender<Event>,
    timeout: Duration,
    others: impl Fn() -> bool,
) -> Result<(), TransferError> {
    let overall_budget = Duration::from_secs(10);
    // Lantern Audio change: a picture the device keeps taking, however slowly, goes on to its end.
    // Only once something else has waited this long (being told to stop, say) is it cut off.
    let others_wait = Duration::from_secs(12);
    let mut waiting_since: Option<Instant> = None;
    let overall_started = Instant::now();
    let chunk_retry = Duration::from_millis(300);
    let chunks = Messenger::build_image_chunks(x, y, img);
    // Lantern Audio change: a picture is never dropped halfway because of a failed input poll;
    // polling stops for the rest of it, and the main loop finds out at its next poll.
    let mut polling = true;
    let mut started = false;

    'attempt: loop {
        if overall_started.elapsed() >= overall_budget {
            error!(
                "Failed to send image after {:?}, dropping frame.",
                overall_started.elapsed()
            );
            return Err(TransferError::Cancelled);
        }

        for chunk in &chunks {
            if waiting_since.is_none() && others() {
                waiting_since = Some(Instant::now());
            }
            if waiting_since.is_some_and(|since| since.elapsed() >= others_wait) {
                error!("A picture took too long, and something else is waiting.");
                return Err(TransferError::Cancelled);
            }

            if let Some(Some(input)) = poll_once(notify_reads.next()).await {
                let _ = event_tx.send(Event::ProcessInputs(input));
            }

            // If a poll is due, handle it.
            if polling
                && poll_tick.is_due()
                && let Some(in_ep) = polled_in_ep.as_mut()
            {
                match run_poll_cycle(messenger, in_ep, event_tx, timeout).await {
                    Ok(()) => poll_tick.advance(),
                    Err(e) => {
                        error!("Failed to Poll Inputs while sending Image: {}", e);
                        polling = false;
                    }
                }
            }

            match messenger.send_chunk(chunk, chunk_retry).await {
                Ok(()) if !started => {
                    started = true;
                    messenger.set_unfinished(Some(chunks.clone()));
                }
                Ok(()) => {}
                Err(TransferError::Cancelled) => {
                    sleep(Duration::from_millis(10)).await;
                    continue 'attempt;
                }
                Err(e) => return Err(e),
            }
        }

        messenger.set_unfinished(None);
        sleep(Duration::from_millis(10)).await;
        return Ok(());
    }
}

/// Lantern Audio change: start the dim timer again; zero means never dim.
fn restart_dim(timer: &mut Timer, after: Duration) {
    match after.is_zero() {
        true => timer.stop(),
        false => timer.reset(after),
    }
}

/// Round-trips a single input poll and handles the result.
async fn run_poll_cycle(
    messenger: &mut Messenger,
    endpoint: &mut EndpointHandle<Interrupt, In>,
    event_tx: &Sender<Event>,
    timeout: Duration,
) -> Result<(), TransferError> {
    messenger.poll_inputs().await?;

    let buf = transfer(endpoint, Vec::with_capacity(64), timeout).await?;
    // Lantern Audio change: a report too short to hold the knobs and
    // buttons is left out, not read as every button let go.
    if let Some(input) = full_report(&buf) {
        let _ = event_tx.send(Event::ProcessInputs(input));
    }
    Ok(())
}

/// Lantern Audio change: an input report as 64 bytes, or None when it's too
/// short to hold the knob turns and the buttons (bytes 4 to 9). Read as it
/// was, a short one would say every button had been let go, turning a held
/// button into a tap.
fn full_report(buf: &[u8]) -> Option<[u8; 64]> {
    if buf.len() < 10 {
        return None;
    }
    let mut input = [0u8; 64];
    let n = buf.len().min(64);
    input[..n].copy_from_slice(&buf[..n]);
    Some(input)
}

pub(crate) trait BeacnControlDeviceRunner: Sealed {
    async fn spawn_event_handler(
        control: Weak<Box<dyn BeacnControlDevice>>,
        rx: Receiver<ControlThreadSender>,
        handler: BeacnDeviceHandle,
        interaction: Option<Sender<Interactions>>,
        poll_timer: Duration,
    ) where
        Self: Sized,
    {
        // Lantern Audio change: the event loop is its own function, so that however it ends (while
        // still waking the device up, say) the queue is always emptied below.
        Self::run_events(&rx, handler, interaction, poll_timer).await;

        // Before we exit, we should drain the remaining receiver queue and make sure all
        // senders it contains are also dropped. This prevents code locking up between end
        // and health send.
        let control = control.upgrade();
        if let Some(control) = &control {
            control.set_sender_enabled(false);
        }
        while let Ok(msg) = rx.try_recv() {
            drop(msg);
        }
        drop(control);

        debug!("Event Handler Terminated");
    }

    /// Runs until told to stop or the device fails.
    async fn run_events(
        rx: &Receiver<ControlThreadSender>,
        handler: BeacnDeviceHandle,
        interaction: Option<Sender<Interactions>>,
        poll_timer: Duration,
    ) where
        Self: Sized,
    {
        // In 1.2.0 build 81+ the Beacn Mix and Mix Create shifted to a 'polling' method
        // of interaction checks. For versions older we need to listen for a notification
        let notify_version = VersionNumber(1, 2, 0, 80);
        let is_notify = handler.fw_version <= notify_version;

        // Timeout Handlers
        let timeout = Duration::from_millis(2000);

        // This is an internal event loop, it's designed to allow Events to trigger other Events
        // when needed (for example, the two different interaction methods can feed into a single
        // handler with the same data).
        let (event_tx, event_rx) = flume::unbounded::<Event>();
        let in_ep = match EndpointHandle::<Interrupt, In>::new(handler.interface.clone(), 0x83) {
            Ok(ep) => ep,
            Err(e) => {
                error!("Failed to open Interrupt IN endpoint: {}", e);
                return;
            }
        };

        let mut messenger = match Messenger::new(handler.interface.clone(), timeout) {
            Ok(messenger) => messenger,
            Err(e) => {
                error!("Failed to create Messenger: {}", e);
                return;
            }
        };

        let mut polled_in_ep: Option<EndpointHandle<Interrupt, In>> = None;
        let mut notify_reads: NotifyType = if is_notify {
            Box::pin(build_notify_read_stream(in_ep))
        } else {
            polled_in_ep = Some(in_ep);
            Box::pin(stream::pending())
        };

        let mut poll_tick = match is_notify {
            true => PollTick::Disabled,
            false => PollTick::Interval(Ticker::new(poll_timer, false)),
        };

        // This tracks the button states (so we can message on Send / Receive)
        let mut old_state = 0;

        let mut is_dimmed = false;
        let mut brightness = DISPLAY_DEFAULT_FULL_BRIGHTNESS;

        if let Err(e) = messenger.ensure_enabled().await {
            error!("Failed to Enable Device: {}", e);
            return;
        }

        if let Err(e) = messenger.set_brightness(brightness).await {
            error!("Failed to Set Default Brightness: {}", e);
            return;
        }

        if let Err(e) = messenger
            .set_button_brightness(BUTTONS_DEFAULT_BRIGHTNESS)
            .await
        {
            error!("Failed to Set Default Button Brightness: {}", e);
            return;
        }

        if let Err(e) = messenger.ping().await {
            error!("Failed to Wake Device: {}", e);
            return;
        }

        sleep(Duration::from_millis(250)).await;

        let mut dim_duration = Duration::from_secs(DISPLAY_DIM_TIME);

        // Create some timers for processing
        let mut dim_timeout = Timer::new(dim_duration);

        // TODO: I should probably use a Macro or a closure to handle the recv
        // In all cases, if a channel has closed, we should abort.
        debug!("Spawning Event Handler");

        'primary: loop {
            // We're using this because we have futures-lite available as an agnostic handler,
            // it's not pretty, but should get the job done. Wait for one of our tasks to fire.
            let event = or(
                or(
                    async {
                        match notify_reads.next().await {
                            Some(input) => Event::Input(input),
                            None => Event::InputEnded,
                        }
                    },
                    or(async { event_rx.recv_async().await.unwrap() }, async {
                        poll_tick.wait().await;
                        Event::Poll
                    }),
                ),
                or(async { Event::Command(rx.recv_async().await) }, async {
                    dim_timeout.wait().await;
                    Event::DimTimeout
                }),
            )
            .await;

            // Now handle the fired task.
            match event {
                Event::Command(msg) => {
                    match msg {
                        Ok(msg) => {
                            match msg {
                                ControlThreadSender::Stop => {
                                    debug!("Stopping Event Handler");
                                    break;
                                }
                                ControlThreadSender::SendMessage(msg, tx) => {
                                    match msg {
                                        Message::KeepAlive => {
                                            if let Err(e) = messenger.ping().await {
                                                error!("Failed to Send Keep-Alive Request: {}", e);
                                                break;
                                            }
                                            let _ = tx.send(());
                                        }
                                        Message::Enabled(enabled) => {
                                            if let Err(e) = messenger.enable(enabled).await {
                                                error!("Failed to Enable Device: {}", e);
                                                break;
                                            }
                                            let _ = tx.send(());
                                        }
                                        Message::Image(x, y, img) => {
                                            if let Err(e) = messenger.ensure_enabled().await {
                                                error!(
                                                    "Failed to Enable Device, dropping Frame: {}",
                                                    e
                                                );
                                                continue 'primary;
                                            }

                                            let send_result = send_image_with_interrupts(
                                                &mut messenger,
                                                x,
                                                y,
                                                &img,
                                                &mut notify_reads,
                                                &mut polled_in_ep,
                                                &mut poll_tick,
                                                &event_tx,
                                                timeout,
                                                || !rx.is_empty() || rx.is_disconnected(),
                                            )
                                            .await;
                                            if let Err(e) = send_result {
                                                error!(
                                                    "Failed to Send Image, dropping Frame: {}",
                                                    e
                                                );
                                                continue 'primary;
                                            }
                                            let _ = tx.send(());
                                        }
                                        Message::DisplayDimTime(timeout) => {
                                            dim_duration = timeout;
                                            // Lantern Audio change: a dimmed screen wakes up, so a
                                            // change (say, to never dimming) shows at once.
                                            if is_dimmed {
                                                is_dimmed = false;
                                                if let Err(e) =
                                                    messenger.set_brightness(brightness).await
                                                {
                                                    error!("Failed to Set Brightness: {}", e);
                                                    break;
                                                }
                                            }
                                            restart_dim(&mut dim_timeout, dim_duration);
                                            let _ = tx.send(());
                                        }
                                        Message::DisplayBrightness(percent) => {
                                            // Lantern Audio change: the wait starts again on a
                                            // screen that's still bright too.
                                            is_dimmed = false;
                                            restart_dim(&mut dim_timeout, dim_duration);
                                            brightness = percent;
                                            if let Err(e) =
                                                messenger.set_brightness(brightness).await
                                            {
                                                error!("Failed to Set Brightness: {}", e);
                                                break;
                                            }
                                            let _ = tx.send(());
                                        }
                                        Message::ButtonBrightness(value) => {
                                            if let Err(e) =
                                                messenger.set_button_brightness(value).await
                                            {
                                                error!("Failed to Set Button Brightness: {}", e);
                                                break;
                                            }
                                            let _ = tx.send(());
                                        }
                                        Message::ButtonColour(b, c) => {
                                            let msg = messenger.set_button_colour(b as u8, c).await;
                                            if let Err(e) = msg {
                                                error!("Failed to Set Button Colour: {}", e);
                                                break;
                                            }
                                            let _ = tx.send(());
                                        }
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            error!("Main Event Receiver Error: {}", e);
                            break;
                        }
                    }
                }
                Event::DimTimeout => {
                    is_dimmed = true;
                    if let Err(e) = messenger.set_brightness(DISPLAY_DIM_BRIGHTNESS).await {
                        error!("Failed to Set DIM brightness: {}", e);
                        break;
                    }
                }
                Event::Input(input) => {
                    let _ = event_tx.send(Event::ProcessInputs(input));
                }
                Event::InputEnded => {
                    error!("Input Receiver Terminated");
                    break;
                }
                Event::Poll => {
                    // Ok, we're at a poll interval, we need to fetch changes to inputs
                    let Some(in_ep) = polled_in_ep.as_mut() else {
                        error!("polled_in_ep is None when Event::Poll can fire");
                        break;
                    };

                    if let Err(e) = run_poll_cycle(&mut messenger, in_ep, &event_tx, timeout).await
                    {
                        error!("Failed to Poll Inputs: {}", e);
                        break;
                    }
                }
                Event::ProcessInputs(input) => {
                    let (changed, state) = Self::on_interaction(input, old_state, &interaction);
                    old_state = state;

                    if !changed {
                        continue;
                    }

                    if is_dimmed {
                        is_dimmed = false;
                        if let Err(e) = messenger.set_brightness(brightness).await {
                            error!("Failed to Set Brightness: {}", e);
                            break;
                        }
                    }
                    restart_dim(&mut dim_timeout, dim_duration);
                }
            }
        }

        // Lantern Audio change: never leave a picture half sent.
        messenger.finish_picture(Duration::from_secs(5)).await;
    }

    fn on_interaction(
        message: [u8; 64],
        last: u16,
        tx: &Option<Sender<Interactions>>,
    ) -> (bool, u16)
    where
        Self: Sized,
    {
        let mut has_interacted = false;

        let dials = &message[4..8];
        for dial in Dials::iter() {
            if dials[dial as usize] != 0 {
                let change = dials[dial as usize] as i8;
                if let Some(tx) = tx {
                    let _ = tx.send(Interactions::DialChanged(dial, change));
                }
                debug!("Dial Moved: {} - {}", dial, change);
                has_interacted = true;
            }
        }

        let buttons = BigEndian::read_u16(&message[8..10]);
        for button in Buttons::iter() {
            let button_pressed = (buttons >> button as u8) & 1;
            if ((last >> button as u8) & 1) != button_pressed {
                if (buttons >> button as u8) & 1 == 1 {
                    if let Some(tx) = tx {
                        let _ = tx.send(Interactions::ButtonPress(button, Press));
                    }
                    debug!("Button Pressed: {}", button);
                    has_interacted = true;
                } else {
                    if let Some(tx) = tx {
                        let _ = tx.send(Interactions::ButtonPress(button, Release));
                    }
                    debug!("Button Released: {}", button);
                    has_interacted = true;
                }
            }
        }
        (has_interacted, buttons)
    }
}

/// Builds an async-friendly background read for the "notify" firmware path, we pass back a stream
/// which can be awaited and will handle message reading, and will trigger when a message arrives.
///
/// We maintain ownership of the endpoint for the run, but when a message arrives we return it
/// back to the caller.
fn build_notify_read_stream(in_ep: EndpointHandle<Interrupt, In>) -> impl Stream<Item = [u8; 64]> {
    // Defensive check, how many consecutive "device gone" reads we'll tolerate before assuming
    // the device is actually dead.
    const MAX_DEVICE_RETRIES: u32 = 10;

    let read_timeout = Duration::from_millis(100);
    stream::unfold(
        (in_ep, 0u32),
        move |(mut ep, mut device_retries)| async move {
            loop {
                match transfer(&mut ep, Vec::with_capacity(64), read_timeout).await {
                    Ok(buf) => {
                        device_retries = 0;
                        // Lantern Audio change: see `full_report`.
                        if let Some(input) = full_report(&buf) {
                            return Some((input, (ep, device_retries)));
                        }
                    }
                    Err(TransferError::Cancelled) => {
                        // Just a read timeout with nothing to report -- the user hasn't moved a
                        // dial or pressed a button recently. Loop and wait again.
                        device_retries = 0;
                    }
                    Err(TransferError::Disconnected) => {
                        device_retries += 1;
                        if device_retries > MAX_DEVICE_RETRIES {
                            warn!(
                                "Device not recovering after {} retries, assuming dead",
                                MAX_DEVICE_RETRIES
                            );

                            return None;
                        }

                        // The assumption here is that when waking from sleep, the interrupt on
                        // the read has been cancelled, and we can safely retry.
                        sleep(Duration::from_millis(100)).await;
                    }
                    Err(usb_error) => {
                        warn!("USB Error while receiving inputs: {}", usb_error);
                        return None;
                    }
                }
            }
        },
    )
}

// Handles the firmware behaviour paths, newer firmwares need polling, older ones don't, so this
// enum lets us cleanly define both cases.
pub enum PollTick {
    Disabled,
    Interval(Ticker),
}

impl PollTick {
    pub async fn wait(&mut self) {
        match self {
            PollTick::Disabled => pending().await,
            PollTick::Interval(ticker) => ticker.tick().await,
        }
    }

    /// Non-blocking check for whether a Poll is due right now, without waiting for it or
    /// advancing the underlying ticker.
    pub fn is_due(&self) -> bool {
        match self {
            PollTick::Disabled => false,
            PollTick::Interval(ticker) => ticker.is_due(),
        }
    }

    /// Advances the underlying ticker to its next deadline, as if `wait()` had just resolved.
    pub fn advance(&mut self) {
        if let PollTick::Interval(ticker) = self {
            ticker.advance();
        }
    }
}

#[cfg(test)]
mod report_tests {
    #[test]
    fn a_short_report_is_left_out() {
        assert_eq!(super::full_report(&[]), None);
        assert_eq!(super::full_report(&[0; 9]), None);
        let r = super::full_report(&[7; 10]).unwrap();
        assert_eq!((r[9], r[10]), (7, 0));
        assert_eq!(super::full_report(&[1; 80]).unwrap(), [1; 64]);
    }
}
