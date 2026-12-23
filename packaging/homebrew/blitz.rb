# typed: strict
# frozen_string_literal: true

cask "blitz" do
  version "0.2.50"

  on_arm do
    sha256 "7066ccb7c0c7dc652207190a746d174528812a617135f42af62446544a71fb33"
    url "https://github.com/h3ma209/Blitz/releases/download/v#{version}/Blitz-macos-arm64.dmg"
  end

  on_intel do
    sha256 "64099ca97c45c33de1c23dd17ac49d664ccda624c613bf46f87d9747b7de8c30"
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
