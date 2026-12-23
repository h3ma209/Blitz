# typed: strict
# frozen_string_literal: true

cask "blitz" do
  version "0.2.49"

  on_arm do
    sha256 "e2f230f31b3274fdf13d27bd9754cab57ec344f0d3e80d4574132e12f7212465"
    url "https://github.com/h3ma209/Blitz/releases/download/v#{version}/Blitz-macos-arm64.dmg"
  end

  on_intel do
    sha256 "8aa928d844185df0524b20d05506dc397347a38707c0f5e11314dc25b6156dfb"
    url "https://github.com/h3ma209/Blitz/releases/download/v#{version}/Blitz-macos-x86_64.dmg"
  end

  name "Blitz"
  desc "AI-native local-first API client with built-in MCP server"
  homepage "https://h3ma209.github.io/Blitz/"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: :monterey

  app "Blitz.app"
  binary "#{appdir}/Blitz.app/Contents/MacOS/Blitz", target: "blitz"

  zap trash: [
    "~/Library/Application Support/blitz",
    "~/Library/Caches/blitz",
  ]

  caveats <<~EOS
    Blitz is currently unsigned (no Apple notarization yet).
    If macOS Gatekeeper blocks launch, run:
      xattr -cr /Applications/Blitz.app
  EOS
end
