class Cairo < Formula
  desc "Pinned GTK 4 dependency for the Nullwave Intel macOS build"
  homepage "https://formulae.brew.sh/formula/cairo"
  url "https://formulae.brew.sh/formula/cairo"
  version "1.18.0"
  keg_only "installed for the Nullwave Intel macOS build"
  bottle do
    root_url "https://ghcr.io/v2/homebrew/core"
    sha256 monterey: "a0368a0df2890afe6e66d1c45c55af4b2cd7eb8bdaf2b3e173fd711a2aad6fb6"
  end
end
