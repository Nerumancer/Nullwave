class Libx11 < Formula
  desc "Pinned GTK 4 dependency for the Nullwave Intel macOS build"
  homepage "https://formulae.brew.sh/formula/libx11"
  url "https://formulae.brew.sh/formula/libx11"
  version "1.8.10"
  keg_only "installed for the Nullwave Intel macOS build"
  bottle do
    root_url "https://ghcr.io/v2/homebrew/core"
    sha256 monterey: "0989016905547b3899a956bbb45a95b6dc50fffab2af5afd6685486bea03281f"
  end
end
