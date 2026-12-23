class Zstd < Formula
  desc "Pinned GTK 4 dependency for the Nullwave Intel macOS build"
  homepage "https://formulae.brew.sh/formula/zstd"
  url "https://formulae.brew.sh/formula/zstd"
  version "1.5.6"
  keg_only "installed for the Nullwave Intel macOS build"
  bottle do
    root_url "https://ghcr.io/v2/homebrew/core"
    sha256 monterey: "b5099f7c339af2fff89af3a844a004b35aba400787ef71e1db6e856889f56557"
  end
end
