cask "lumen" do
  version "1.0.0"
  sha256 :no_check # Replace with release SHA256SUMS.txt digest on tag publish

  url "https://github.com/<ORG>/lumen/releases/download/v#{version}/Lumen Player_#{version}_aarch64.dmg"
  name "Lumen Player"
  desc "Free GPLv3 HDR video player for macOS powered by libmpv and Rust"
  homepage "https://github.com/<ORG>/lumen"

  depends_on macos: ">= :sonoma"
  depends_on arch: :arm64

  app "Lumen Player.app"

  zap trash: [
    "~/Library/Application Support/Lumen",
    "~/Library/Caches/org.lumenplayer.desktop",
  ]
end
