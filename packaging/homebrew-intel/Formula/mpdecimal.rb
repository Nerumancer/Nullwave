class Mpdecimal < Formula
  desc "Pinned GTK 4 dependency for the Nullwave Intel macOS build"
  homepage "https://formulae.brew.sh/formula/mpdecimal"
  url "https://formulae.brew.sh/formula/mpdecimal"
  version "4.0.0"
  keg_only "installed for the Nullwave Intel macOS build"
  bottle do
    root_url "https://ghcr.io/v2/homebrew/core"
    sha256 monterey: "d221a65ac14939540c67765b31b60b8b2fea7adee53aec2fd9b09d1aec430e2b"
  end
end
