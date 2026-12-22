cask "rustnote" do
  version "0.2.1"
  sha256 "96f0057c8bed444098239d36a35e3da93708f5391a689501f3f999e786d529bd"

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
