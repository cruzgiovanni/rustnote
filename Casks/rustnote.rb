cask "rustnote" do
  version "0.2.0"
  sha256 "62d30a36fcaa35ac1ffaf3d4dc6efcd0e5635ed4505dcbaa4a5024668d25292b"

  url "https://github.com/cruzgiovanni/rustnote/releases/download/v#{version}/Rustnote.zip"
  name "Rustnote"
  desc "Quick notepad that stays out of the way"
  homepage "https://github.com/cruzgiovanni/rustnote"

  depends_on arch: :arm64
  depends_on macos: :big_sur

  app "Rustnote.app"

  postflight_steps do
    run "/usr/bin/xattr", args: ["-dr", "com.apple.quarantine", "{{appdir}}/Rustnote.app"]
  end
end
