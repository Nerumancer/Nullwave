class Fribidi < Formula
  desc "Pinned GTK 4 dependency for the Nullwave Intel macOS build"
  homepage "https://formulae.brew.sh/formula/fribidi"
  url "https://formulae.brew.sh/formula/fribidi"
  version "1.0.15"
  keg_only "installed for the Nullwave Intel macOS build"
  bottle do
    root_url "https://ghcr.io/v2/homebrew/core"
    sha256 monterey: "7b5e17ea92b11e12f2d73faf9b61b829b42e95f656a57d9c61333177188d5824"
  end
end
