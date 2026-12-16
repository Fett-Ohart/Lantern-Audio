# Device access (udev)

Newer systems (systemd 257.7 and later) already let you use Beacn devices.
On older systems, install the rule once:

```
sudo cp packaging/udev/70-lantern-audio-beacn.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules && sudo udevadm trigger
```

Then unplug the device and plug it back in.

Mic and Studio users on alsa-ucm-conf older than 1.2.15 may also need the
community ALSA UCM profiles from beacn-on-linux/beacn-ucm-profiles for the
audio channels to show up correctly.
