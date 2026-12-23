class Libxcb < Formula
  desc "Pinned GTK 4 dependency for the Nullwave Intel macOS build"
  homepage "https://formulae.brew.sh/formula/libxcb"
  url "https://formulae.brew.sh/formula/libxcb"
  version "1.17.0"
  keg_only "installed for the Nullwave Intel macOS build"
  bottle do
    root_url "https://ghcr.io/v2/homebrew/core"
    sha256 monterey: "32b18a3b435be0f22af8cbf093fbd6f299a7265982e7cde07c3b6e4642817604"
  end
end
