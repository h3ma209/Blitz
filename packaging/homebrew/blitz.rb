# typed: strict
# frozen_string_literal: true

cask "blitz" do
  version "0.2.52"

  on_arm do
    sha256 "d16f68a0d84c3322ecc88b6e7bb25d61089a06e972eda6042f8661df4cce490f"
    url "https://github.com/h3ma209/Blitz/releases/download/v#{version}/Blitz-macos-arm64.dmg"
  end

  on_intel do
    sha256 "0a4e2ea37d0a3536c35b739f2ad40f9c4231d3b0533eca0f052cd5ad53a6196f"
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
