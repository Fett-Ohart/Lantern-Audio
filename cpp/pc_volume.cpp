// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
// PawOS's own volume, the one of its volume panel and the keyboard's volume
// keys: the slider of the sound card. See src/pc_volume.rs.
#ifdef _WIN32
#include <windows.h>
#include <mmsystem.h>
#include <mmreg.h>
#include <algorithm>

#ifndef DRVM_MAPPER_PREFERRED_GET
#define DRVM_MAPPER_PREFERRED_GET (0x2000 + 21)
#endif

namespace {
// Opened for each look: another headset may be the one that plays by now.
struct Card {
    HMIXER mixer = nullptr;
    MIXERCONTROLW volume{}, mute{};
    bool hasMute = false;
    DWORD channels = 1;

    bool find(DWORD line, DWORD type, MIXERCONTROLW &to) {
        MIXERLINECONTROLSW l{};
        l.cbStruct = sizeof l;
        l.dwLineID = line;
        l.dwControlType = type;
        l.cControls = 1;
        l.cbmxctrl = to.cbStruct = sizeof to;
        l.pamxctrl = &to;
        return !mixerGetLineControlsW(reinterpret_cast<HMIXEROBJ>(mixer), &l, MIXER_OBJECTF_HMIXER | MIXER_GETLINECONTROLSF_ONEBYTYPE);
    }
    bool details(const MIXERCONTROLW &c, DWORD count, DWORD *values, bool set) {
        MIXERCONTROLDETAILS d{};
        d.cbStruct = sizeof d;
        d.dwControlID = c.dwControlID;
        d.cChannels = count;
        d.cbDetails = sizeof(DWORD);
        d.paDetails = values;
        const auto m = reinterpret_cast<HMIXEROBJ>(mixer);
        return !(set ? mixerSetControlDetails(m, &d, MIXER_OBJECTF_HMIXER | MIXER_SETCONTROLDETAILSF_VALUE)
                     : mixerGetControlDetailsW(m, &d, MIXER_OBJECTF_HMIXER | MIXER_GETCONTROLDETAILSF_VALUE));
    }
    Card() {
        DWORD wave = 0, status = 0;
        UINT id = 0;
        if (waveOutMessage(reinterpret_cast<HWAVEOUT>(static_cast<UINT_PTR>(WAVE_MAPPER)), DRVM_MAPPER_PREFERRED_GET, reinterpret_cast<DWORD_PTR>(&wave), reinterpret_cast<DWORD_PTR>(&status))
            || (wave != DWORD(-1) && mixerGetID(reinterpret_cast<HMIXEROBJ>(static_cast<UINT_PTR>(wave)), &id, MIXER_OBJECTF_WAVEOUT))
            || mixerOpen(&mixer, id, 0, 0, MIXER_OBJECTF_MIXER)) {
            mixer = nullptr;
            return;
        }
        MIXERLINEW line{};
        line.cbStruct = sizeof line;
        line.dwComponentType = MIXERLINE_COMPONENTTYPE_DST_SPEAKERS;
        if (mixerGetLineInfoW(reinterpret_cast<HMIXEROBJ>(mixer), &line, MIXER_OBJECTF_HMIXER | MIXER_GETLINEINFOF_COMPONENTTYPE)
            || !find(line.dwLineID, MIXERCONTROL_CONTROLTYPE_VOLUME, volume) || volume.Bounds.dwMaximum <= volume.Bounds.dwMinimum) {
            mixerClose(mixer);
            mixer = nullptr;
            return;
        }
        channels = (volume.fdwControl & MIXERCONTROL_CONTROLF_UNIFORM) ? 1 : std::clamp<DWORD>(line.cChannels, 1, 8);
        hasMute = find(line.dwLineID, MIXERCONTROL_CONTROLTYPE_MUTE, mute);
    }
    ~Card() {
        if (mixer) mixerClose(mixer);
    }
    Card(const Card &) = delete;
    Card &operator=(const Card &) = delete;
};
} // namespace

// With `set`, makes it `*level` (0 to 1) and `*muted` first. Gives back in
// both how it is now. False without a sound card, or one without a slider.
extern "C" bool lantern_pc_volume(bool set, float *level, bool *muted)
{
    Card c;
    DWORD v[8] = {}, quiet = *muted;
    if (!c.mixer || !c.details(c.volume, c.channels, v, false)) return false;
    const DWORD low = c.volume.Bounds.dwMinimum;
    const double range = c.volume.Bounds.dwMaximum - low;
    if (set) {
        // Louder on one side stays that way.
        const double loudest = *std::max_element(v, v + c.channels) - low, want = std::clamp(double(*level), 0.0, 1.0) * range;
        for (DWORD i = 0; i < c.channels; i++) v[i] = low + DWORD((loudest > 0 ? (v[i] - low) * want / loudest : want) + 0.5);
        // Muting comes before a change of the volume, unmuting after it.
        if (c.hasMute && quiet) c.details(c.mute, 1, &quiet, true);
        c.details(c.volume, c.channels, v, true);
        if (c.hasMute && !quiet) c.details(c.mute, 1, &quiet, true);
        if (!c.details(c.volume, c.channels, v, false)) return false;
    }
    *level = float((*std::max_element(v, v + c.channels) - low) / range);
    quiet = 0;
    *muted = c.hasMute && c.details(c.mute, 1, &quiet, false) && quiet;
    return true;
}
#endif
