# Device access (udev)

Newer systems (systemd 257.7 and later) already let you use Beacn devices,
and Lantern Audio's packages install this rule themselves. With the
AppImage, Lantern Audio offers a button on the Devices page, "Allow Lantern
Audio to use your Beacn gear", which adds the rule after asking for your
password, with no terminal. Settings can remove it again. On the newer
systems above, Lantern Audio can still use your Beacn gear after that.

To add it by hand instead:

```
sudo cp packaging/udev/70-lantern-audio-beacn.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules && sudo udevadm trigger
```

Then unplug the device and plug it back in.

Mic and Studio users on alsa-ucm-conf older than 1.2.15 may also need the
community ALSA UCM profiles from beacn-on-linux/beacn-ucm-profiles for the
audio channels to show up correctly.
