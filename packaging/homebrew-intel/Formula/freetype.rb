class Freetype < Formula
  desc "Pinned GTK 4 dependency for the Nullwave Intel macOS build"
  homepage "https://formulae.brew.sh/formula/freetype"
  url "https://formulae.brew.sh/formula/freetype"
  version "2.13.2"
  keg_only "installed for the Nullwave Intel macOS build"
  bottle do
    root_url "https://ghcr.io/v2/homebrew/core"
    sha256 monterey: "3364e85d2b4be0501767cb78da69a6d0c56009228b16844eb93b8348e099c44c"
  end
end
