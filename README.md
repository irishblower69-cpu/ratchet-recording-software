# Ratchet Recording Software

A free screen recorder and live streamer for Windows from the DeadRAC project. Written in Rust, laid out like OBS, styled after the DeadRAC in-game menu. No time limit, no size limit, no watermark.

![Video settings](docs/video.png)

## Get it

Download the zip from [Releases](../../releases), unpack it anywhere and start **Ratchet Recording Software.exe**. Nothing needs installing. Windows 10 or 11, 64-bit.

Windows may warn about an unknown publisher, because the program is not signed.

## What it does

- **Record** the whole screen, part of it (drag a frame, move it while recording), one window, a whole app, or a game
- **Click the window or app you want** on the screen, and record only that program's sound if you like
- **1440p at 120 or 165 fps, 4K at 60**, or any other size and frame rate
- **Go live** to Twitch, YouTube, Kick or any RTMP server, at a different size and bitrate than your recording
- **Replay buffer**: save the last 15 seconds to 5 minutes after something good happens
- **Scenes** with cameras, pictures and text on top
- **Desktop sound and microphone** with volume, mute, level meters, noise removal and separate tracks
- **Pause, hotkeys that work in games, MP4, MKV or MOV, file splitting, missed-frame counter**
- **Finds the best encoder in your PC**: NVIDIA, AMD or Intel graphics, or the processor
- **Speed test** that shows what your PC can record smoothly

## Preview window

**Preview window** on the Studio tab opens the live picture in its own window on top of everything. Recordings and streams cannot see that window, even when they capture the whole screen. Needs Windows 10 version 2004 or newer.

## Smooth video

Add your own videos on the **Smooth video** tab and get 60 fps versions of them. New in-between frames are drawn on your graphics card, and your original files are never changed.

- Same size as the video, 720p, 1080p, 1440p or 4K
- **One graphics card or several together**: they share the work, and a faster card does more of it
- Scene cuts stay clean, sound is kept, upright phone videos and HDR are handled

![Smooth video](docs/smooth.png)

![Adding a source](docs/add-source.png)

## Good to know

- Recording faster than your screen refreshes repeats frames. Real 165 fps needs a 165 Hz screen or a game source running that fast.
- Copy-protected video, such as Netflix, records as a black picture.
- Tested on an NVIDIA RTX 3060 Ti and on the processor. AMD and Intel encoding is built in but not tested yet.
- Smooth video needs a graphics card with a current driver. Making a video bigger cannot add detail it never had. Two cards were tested together: an RTX 3060 Ti and a GTX 1660 SUPER.
- Your stream key is encrypted for your Windows account and never leaves your PC except to the service you stream to.

## Build it yourself

Install Rust and the Visual Studio C++ build tools, clone this project into any folder, then run:

```powershell
powershell -ExecutionPolicy Bypass -File build.ps1
```

The finished app is in the `app` folder. The tools for Smooth video are downloaded from this project's release and checked. `smooth/build-worker.ps1` rebuilds the frame worker from source.

The engine files are copied from OBS Studio 33.0.3 if you have it, otherwise downloaded from this project's first release and checked. Nothing depends on where the folder is.

`python tests/check_portable.py app` looks inside every built file for folders or addresses that belong to one PC.

## License

GPL v2 or later, see [LICENSE](LICENSE). Capture, encoding and streaming use the [OBS](https://obsproject.com) engine; see [THIRD_PARTY.md](THIRD_PARTY.md). Not made or endorsed by the OBS Project.
