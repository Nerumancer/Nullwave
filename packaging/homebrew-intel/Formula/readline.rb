class Readline < Formula
  desc "Pinned GTK 4 dependency for the Nullwave Intel macOS build"
  homepage "https://formulae.brew.sh/formula/readline"
  url "https://formulae.brew.sh/formula/readline"
  version "8.2.13"
  keg_only "installed for the Nullwave Intel macOS build"
  bottle do
    root_url "https://ghcr.io/v2/homebrew/core"
    sha256 monterey: "5e5ae8819679057596a21cfde4f575d33c87db70151386d01579bc2863b948fd"
  end
end
