# DownloadManager v0.4.10

The opening animation now follows the saved Dark or Light theme from its first frame. Dark is the default for new profiles and profiles with no saved theme.

- The queue and Settings remember separate window sizes and positions across restarts. Windows on disconnected displays are brought into a reachable monitor work area.
- Drag the title and grip in the quick downloads panel to move it. The panel remembers where you put it and opens near the tray icon on first use.

[Changes since v0.4.9](https://github.com/siarheisinelnikau/download-manager/compare/v0.4.9...v0.4.10)

# DownloadManager v0.4.9

Three large document pieces now sweep into view and assemble into a single file. The finished document flies into the first visible download card or onto the empty queue's illustration as the real window appears.

- Reopening a hidden window from the app shortcut follows the launch splash preference. The tray preference independently controls openings initiated from the tray.
- The Ubuntu window honors the desktop animation preference even when the tray backend is unavailable. Reduced motion shows one still and the app remains ready for immediate dismissal.

[Changes since v0.4.8](https://github.com/siarheisinelnikau/download-manager/compare/v0.4.8...v0.4.9)

# DownloadManager v0.4.8

The opening screen now follows a file from incoming data streams to a completed download, then reveals the real queue or tray popup. The app combines original cobalt artwork with an animated document and uses a composed still when system animations are disabled.

- Click, tap or press a key to skip the opening immediately. Keyboard navigation remains available as the queue or popup appears.
- The launch and tray splash preferences retain their saved values. A quiet background launch still stays in the tray.

[Changes since v0.4.7](https://github.com/siarheisinelnikau/download-manager/compare/v0.4.7...v0.4.8)

# DownloadManager v0.4.7

DownloadManager has a branded opening screen that matches its app icon and saved light or dark theme. Settings lets you control it independently for ordinary launches and for opening DownloadManager from the tray.

- New installations and existing settings show the splash on a visible launch and open directly from the tray. Save changes to keep either preference across restarts. On systems with reduced motion, the splash uses a single still frame.
- Launch with `--background` to start quietly in the tray. Opening the executable again activates the existing instance. Repeating the background command leaves it in the background.
- The Windows x64 download is now named `DownloadManager-v0.4.7.exe`. The current updater recognizes the new filename, and the Ubuntu package retains its platform and architecture name.

[Changes since v0.4.6](https://github.com/siarheisinelnikau/download-manager/compare/v0.4.6...v0.4.7)

# DownloadManager v0.4.6

The Ubuntu package includes the DownloadManager Tray companion for GNOME 45–50. With that component and Ubuntu AppIndicators enabled, right-click opens GNOME Shell's own menu and left-click opens the compact download view. GNOME discovers the new component after signing out and back in. Enable DownloadManager Tray once through Extensions or `gnome-extensions enable download-manager@siarheisinelnikau`.

# DownloadManager v0.4.5

The Linux XEmbed tray menu uses the system GTK theme with its default spacing and shape. Left-click opens the compact download view, and right-click opens the menu beside the icon.

# DownloadManager v0.4.4

On GNOME with a compatible legacy XEmbed tray, the tray icon's background is clipped to the round mark. Left-click opens the compact download view and right-click opens the menu.

# DownloadManager v0.4.3

On Ubuntu with an XEmbed tray, right-click opens a menu using the system GTK theme. It aligns with the icon and opens inward from either panel edge. Left-click still toggles the compact download view.

# DownloadManager v0.4.2

The compact Linux tray window opens near the click or pointer and stays inside the corresponding monitor. The package also includes the separate left- and right-click actions from v0.4.1.

# DownloadManager v0.4.1

On Ubuntu desktops with X11 tray support, left-click the tray icon to open the compact download view and right-click to open the menu. On AppIndicator-only desktops, the menu keeps **Quick download view**.

# DownloadManager v0.4.0

- Active downloads show a 30-second speed graph, smoothed speed and ETA. The main queue and compact tray window animate progress between reports at roughly 60 frames per second.
- Parallel downloading is on by default with up to 32 HTTP connections per file. Settings can change the connection count or turn parallel downloading off. Small files use fewer connections. The downloader uses one connection when the server cannot supply validated byte ranges.
- Ubuntu amd64 has an installable package with an application launcher, folder picker, AppIndicator tray menu and compact download window. Its interface runs on X11 or XWayland.
- The updater uses the shared rust-auto-updator 0.4.1 core for both the Windows executable and Ubuntu package. Ubuntu installation runs through apt and polkit while the window remains responsive.
- Release filenames follow the Space Sniffer convention. Use `DownloadManager-v0.4.0-windows-amd64.exe` and `DownloadManager-v0.4.0-ubuntu-amd64.deb` with tag `v0.4.0`. Windows v0.3.0 users need one manual executable replacement to pick up the new naming scheme.

## Verification

The workflow includes Windows and Ubuntu builds, format/lint checks and local HTTP fixtures. The Ubuntu job also captures a settings frame under Xvfb. On Ubuntu 26.04.1, 39 Rust tests passed. A live test verified 32 concurrent range requests, the speed graph, matching file SHA-256, continued transfer while hidden, and tray restoration and quit.
