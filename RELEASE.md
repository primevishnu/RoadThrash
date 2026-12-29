# Road Thrash 1.0 release notes

Road Thrash is a native, offline Windows game. The release includes a portable ZIP and optional per-user installation. The default display mode is a 1920 x 1080 window at 100% 3D resolution.

| Area | What the release delivers | How to check it |
| --- | --- | --- |
| First launch and navigation | Live title screen, controls, track preview, garage and settings. Menus respond to mouse and keyboard. | Launch the executable. Use the title shortcuts and the Settings Back button from both title and pause. |
| Gameplay and progression | Six highways, persistent payouts and records, bike purchases and four types of tuning upgrades. | Complete a race, equip or tune a bike and relaunch. Inspect the track records and garage. |
| Readability and comfort | Anti-aliased system fonts, keyboard focus, reduced motion, steering sensitivity, Auto-Gas and master volume. | Read game text at the target window size. Compare alternate settings during a race. |
| Graphics and pacing | Vulkan and Direct3D 12 selection, Full HD output, separate 3D scaling, VSync and frame caps, live F3 timing. | Verify both APIs on available drivers. Check scene resolution after switching scales. |
| Local operation | Save and settings files in the Windows user profile, local logs and error diagnostics, no account or connection required. | Relaunch after saving and run --diag. |
| Delivery and upgrades | Embedded Windows icon and version metadata, portable archive, checksums, optional per-user install and uninstall. | Run Verify-Release.ps1. Verify the checksum and test installation and removal. |

## Research used

- Microsoft's Xbox guidance prioritizes readable menu and HUD labels, including actionable prompts. The game uses rasterized TrueType text rendered at the window resolution. [Xbox Accessibility Guideline 101](https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/101)
- Xbox guidelines call for control over automatic camera motion and visual distractions, and separate testing for photosensitive effects. Reduced Motion covers major camera and screen effects. A formal photosensitivity assessment is pending. [Motion settings](https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/117) and [photosensitivity](https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/118)
- Microsoft describes portable and installed distribution paths and signing requirements for Store releases. The local Windows bundle is unsigned. Store or managed distribution would require its own signing and deployment validation. [Windows distribution paths](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/choose-distribution-path) and [Win32 Store distribution](https://learn.microsoft.com/en-us/windows/apps/distribute-through-store/how-to-distribute-your-win32-app-through-microsoft-store)

## Verification boundaries

The automated release check covers Rust tests, the local Windows build, GPU initialization, 12 Full HD snapshots, Windows executable metadata and file hashes. Use the benchmark output to compare builds on the same GPU. The release has no formal accessibility certification or multi-device compatibility certification.
