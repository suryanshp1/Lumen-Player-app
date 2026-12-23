cask "lumen" do
  version "1.0.0"
  sha256 "0000000000000000000000000000000000000000000000000000000000000000"

  url "https://github.com/suryanshp1/Lumen-Player-app/releases/download/v#{version}/LumenPlayer_#{version}_aarch64.dmg"
  name "Lumen Player"
  desc "GPLv3 HDR video player built with Rust, Tauri v2, and libmpv"
  homepage "https://lumen-player-web.pages.dev/"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on arch: :arm64
  depends_on macos: :sonoma

  app "Lumen Player.app"

  uninstall quit: "org.lumenplayer.desktop"

  zap trash: [
    "~/Library/Application Support/Lumen",
    "~/Library/Caches/org.lumenplayer.desktop",
    "~/Library/Preferences/org.lumenplayer.desktop.plist",
    "~/Library/Saved Application State/org.lumenplayer.desktop.savedState",
    "~/Library/WebKit/org.lumenplayer.desktop",
  ]

  caveats <<~EOS
    Lumen Player is ad-hoc signed (not notarized with an Apple Developer ID).
    If macOS Gatekeeper blocks #{token} on first launch, run:
      xattr -cr "#{appdir}/Lumen Player.app"

    On macOS 15+, allow Local Network access when prompted to use LAN casting,
    SSDP discovery, and the QR mobile remote.
  EOS
end
