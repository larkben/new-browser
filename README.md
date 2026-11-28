# Current

Current is a small, single-window browser written in Rust. It uses the operating system's webview rather than shipping a separate rendering engine. On macOS, that means WebKit.

## Run

Install a recent stable Rust toolchain (Rust 1.92 or newer), then run:

```sh
cargo run --release
```

Enter a URL or a search in the address bar. Searches use DuckDuckGo. Use the toolbar to go back, forward, reload, or return home; Command-L focuses the address bar. To open a local development server, include `http://` explicitly.

Use + to open a tab and × to close it. New-window links open in a new tab. Each tab keeps its own page and history while the app is open. Click the star in the address bar to save or remove a bookmark; the bookmarks button opens your saved list. Settings lets you choose system, light, or dark appearance for Current's interface and home page. Your appearance and bookmarks are saved in the system configuration directory.

The home page links to references and literature for mathematics and research. In Settings, optional Focus mode blocks navigation to domains you add, including their subdomains. It starts off with an empty list; you can turn it off or edit the list at any time. It is a navigation aid, not a network firewall: already-open pages, requests made by scripts, and content embedded on other sites are not comprehensively filtered.

Downloads use WebKit and are saved in the system Downloads folder. The downloads view shows received bytes and a progress bar when WebKit knows the total; otherwise it shows an indeterminate bar. The list lasts for the current session. A tab stays open while its downloads are running. Websites control their own appearance. Tabs and download history do not persist between launches.

Completed downloads have a **Show in Finder** button; it selects the saved file without opening it. If the file has moved, Current reports that it is no longer at the original location.

## Apple passkeys

Current uses macOS WebKit, which handles website WebAuthn requests and the system's passkey interface. General-purpose passkeys require macOS 13.3 or later and Apple's managed `com.apple.developer.web-browser.public-key-credential` entitlement; the unsigned `cargo run` build cannot provide it. Apple requires the Account Holder of an organization developer account to [request the entitlement](https://developer.apple.com/contact/request/macos-browsers-passkeys/) for a qualifying browser. Approval is not guaranteed.

The project includes an entitlement template at `macos/Passkeys.entitlements` and a local bundle script: `sh macos/package.sh` creates `target/Current.app` if that path does not already exist. It is unsigned and is not passkey-enabled. After Apple grants the capability, use the actual registered bundle identifier in `macos/Info.plist`, provision and sign the app with a matching profile and the entitlement, then verify registration and sign-in against a test relying party using a dedicated test account. Do not ad-hoc sign and assume the entitlement is granted. The app receives HTTP and HTTPS URLs delivered by macOS; it does not register itself as the default browser.

Apple documents that ordinary embedded WebKit apps are limited to their associated domains, while the browser entitlement permits requests for any relying party. Current delegates the authentication ceremony and credential handling to WebKit and macOS; it does not implement its own passkey store or intercept private keys. See Apple's [passkey browser guidance](https://developer.apple.com/documentation/authenticationservices/passkey-use-in-web-browsers) and [entitlement requirements](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.web-browser.public-key-credential).

The project carries a local Wry 0.58.2 patch in `vendor/wry` to expose macOS WebKit's native download progress and destination, enforce navigation policy for download actions and final responses, and accept bridge messages only from top-level frames. It preserves WebKit's own download handling and authentication. Review these local changes when updating Wry.

Current denies new camera and microphone requests, limits top-level navigation and downloads to HTTP(S), rejects addresses with embedded credentials, and limits browser commands to top-level frames. Other macOS permission types are handled by WebKit and the operating system; permissions previously granted may not be intercepted. HTTP remains available for local development and legacy sites, so it is not encrypted. This is an early browser, not a hardened security product: it has not had an independent security audit and does not yet implement Safe Browsing, certificate transparency checks, per-site permission controls, or a download reputation scanner. Keep macOS updated for WebKit security fixes.

This version is intended for macOS. Extensions, a custom rendering engine, and a complete browser security model are outside its current scope. The size and speed depend on the system webview and the sites being visited.
