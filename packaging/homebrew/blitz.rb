# typed: strict
# frozen_string_literal: true

cask "blitz" do
  version "0.2.53"

  on_arm do
    sha256 "60e3de50cd7cb6d41ba14a20964d8e2a006eefb1f63387597bfa1eddf61b72f5"
    url "https://github.com/h3ma209/Blitz/releases/download/v#{version}/Blitz-macos-arm64.dmg"
  end

  on_intel do
    sha256 "e875c81a30f6caac2e643ede0116526bee07a8a6ccebf072fad4af609d55263d"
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
