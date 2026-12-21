cask "rustnote" do
  version "0.1.0"
  sha256 "0ecf41e0caaecc7beaeee84f7e46068cce6946b187c0688e9104881ccdbd0842"

  url "https://github.com/cruzgiovanni/rustnote/releases/download/v#{version}/Rustnote.zip"
  name "Rustnote"
  desc "Quick notepad that stays out of the way"
  homepage "https://github.com/cruzgiovanni/rustnote"

  depends_on arch: :arm64
  depends_on macos: ">= :big_sur"

  app "Rustnote.app"

  postflight do
    system_command "/usr/bin/xattr",
                   args: ["-dr", "com.apple.quarantine", "#{appdir}/Rustnote.app"]
  end
end
