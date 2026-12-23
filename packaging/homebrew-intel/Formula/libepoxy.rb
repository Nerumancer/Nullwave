class Libepoxy < Formula
  desc "Pinned GTK 4 dependency for the Nullwave Intel macOS build"
  homepage "https://formulae.brew.sh/formula/libepoxy"
  url "https://formulae.brew.sh/formula/libepoxy"
  version "1.5.10"
  keg_only "installed for the Nullwave Intel macOS build"
  bottle do
    root_url "https://ghcr.io/v2/homebrew/core"
    sha256 monterey: "9ec0246218c3d31cfce70e1a492f7cdc03884f638d9986be28bec0b769d6648b"
  end
end
