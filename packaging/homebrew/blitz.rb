# typed: strict
# frozen_string_literal: true

cask "blitz" do
  version "0.2.35"
  sha256 "1e4a96c80b14a856dde43fe53aeb1b0a87f8640ed451c3c65bac11e527e42b41"

  url "https://github.com/h3ma209/Blitz/releases/download/v#{version}/Blitz-macos-arm64.dmg"
  name "Blitz"
  desc "AI-native local-first API client with built-in MCP server"
  homepage "https://h3ma209.github.io/Blitz/"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on arch: :arm64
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
