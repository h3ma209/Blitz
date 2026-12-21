# typed: strict
# frozen_string_literal: true

cask "blitz" do
  version "0.2.44"

  on_arm do
    sha256 "b84694d2f31fd7372f6b40b3d3bd74a4d196e61b9aa73fdcd1f68e964f82a03f"
    url "https://github.com/h3ma209/Blitz/releases/download/v#{version}/Blitz-macos-arm64.dmg"
  end

  on_intel do
    sha256 "ee8f6e84397b6e9965ff9ddc28a33c0a5b1cec6cfdf9d7143873aaba4896bfe9"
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
