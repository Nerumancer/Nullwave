class Sqlite < Formula
  desc "Pinned GTK 4 dependency for the Nullwave Intel macOS build"
  homepage "https://formulae.brew.sh/formula/sqlite"
  url "https://formulae.brew.sh/formula/sqlite"
  version "3.46.1"
  keg_only "installed for the Nullwave Intel macOS build"
  bottle do
    root_url "https://ghcr.io/v2/homebrew/core"
    sha256 monterey: "0f6e20de908628b8b8b761b2c1231650757a508368860a4055fcc4ad8240ba72"
  end
end
