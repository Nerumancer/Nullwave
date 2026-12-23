class Icu4c < Formula
  desc "Pinned GTK 4 dependency for the Nullwave Intel macOS build"
  homepage "https://formulae.brew.sh/formula/icu4c"
  url "https://formulae.brew.sh/formula/icu4c"
  version "74.2"
  keg_only "installed for the Nullwave Intel macOS build"
  bottle do
    root_url "https://ghcr.io/v2/homebrew/core"
    sha256 monterey: "899c8988186ea890db0be552eea88bd94496cd4b84217febe89c9b84c9acab7a"
  end
end
