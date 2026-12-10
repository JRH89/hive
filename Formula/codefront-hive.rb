class CodefrontHive < Formula
  desc "Terminal multiplexer for AI coding agents"
  homepage "https://hive.codefrontlabs.com/"
  version "0.6.2"
  license "MIT"
  conflicts_with "hive", because: "both install a hive executable"

  on_macos do
    on_arm do
      url "https://github.com/JRH89/hive/releases/download/v0.6.2/hive-aarch64-apple-darwin.tar.gz"
      sha256 "113bd3789afe59cf9801a513d54d9fe24f55a9055605f3bf52369f465d934697"
    end
    on_intel do
      url "https://github.com/JRH89/hive/releases/download/v0.6.2/hive-x86_64-apple-darwin.tar.gz"
      sha256 "07c29311272ab9037081bf3a40042e5448ab92f3e98bba7129390a9ac8ea6f38"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/JRH89/hive/releases/download/v0.6.2/hive-aarch64-unknown-linux-musl.tar.gz"
      sha256 "d0784ac8298c010884d1aa5d85d067f1d2cf2d1262c5bd28f72679620343ddcc"
    end
    on_intel do
      url "https://github.com/JRH89/hive/releases/download/v0.6.2/hive-x86_64-unknown-linux-musl.tar.gz"
      sha256 "03edd978bd0681415a4f7d1e898fa6c27e4477bf691f5ca50b710aaa998717f6"
    end
  end

  def install
    bin.install "hive", "hived"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/hive --version")
    assert_predicate bin/"hived", :executable?
  end
end
