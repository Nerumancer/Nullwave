class Fontconfig < Formula
  desc "Pinned GTK 4 dependency for the Nullwave Intel macOS build"
  homepage "https://formulae.brew.sh/formula/fontconfig"
  url "https://formulae.brew.sh/formula/fontconfig"
  version "2.15.0"
  keg_only "installed for the Nullwave Intel macOS build"
  bottle do
    root_url "https://ghcr.io/v2/homebrew/core"
    sha256 monterey: "470c4c7982cdffd7abf44f18a6614830112484d493e0559d406a90bea19adee9"
  end
end
