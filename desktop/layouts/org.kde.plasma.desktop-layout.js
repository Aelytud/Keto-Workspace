// First start of a home folder: the Sencium panel and the Keto wallpaper.
var panel = new Panel;
panel.location = "bottom";
panel.height = 48;
panel.floating = false;

var menu = panel.addWidget("org.kde.plasma.kickoff");
menu.currentConfigGroup = ["General"];
menu.writeConfig("icon", "keto");
menu.writeConfig("compactMode", true);
menu.writeConfig("alphaSort", true);
menu.writeConfig("applicationsDisplay", 1);

var tasks = panel.addWidget("org.kde.plasma.icontasks");
tasks.currentConfigGroup = ["General"];
tasks.writeConfig("launchers", [
  "applications:systemsettings.desktop",
  "applications:org.kde.konsole.desktop",
  "applications:org.kde.dolphin.desktop",
  "applications:firefox.desktop",
  "applications:org.mozilla.Thunderbird.desktop",
  "applications:code-oss.desktop",
  "applications:obsidian.desktop",
  "applications:libreoffice-startcenter.desktop"
]);

panel.addWidget("org.kde.plasma.panelspacer");

// One click to the overlays; the shortcuts are Meta+Shift+T and Meta+Shift+W.
["sencium-theme-switcher", "sencium-wallpaper-switcher"].forEach(function (id) {
  var button = panel.addWidget("org.kde.plasma.icon");
  button.writeConfig("url", "file:///usr/share/applications/" + id + ".desktop");
});
panel.addWidget("org.kde.plasma.systemtray");

var clock = panel.addWidget("org.kde.plasma.digitalclock");
clock.currentConfigGroup = ["Appearance"];
clock.writeConfig("dateFormat", "custom");
clock.writeConfig("customDateFormat", "dd.MM.yyyy");
clock.writeConfig("use24hFormat", 2);

desktops().forEach(function (d) {
  d.wallpaperPlugin = "org.kde.image";
  d.currentConfigGroup = ["Wallpaper", "org.kde.image", "General"];
  d.writeConfig("Image", "file:///usr/share/backgrounds/keto/keto-wallpaper.png");

  // The dotted Nothing clock of the dotfiles. On the left, because the screen has its final size
  // only once a browser is connected.
  d.addWidget("com.jaxparrow07.nothingkdewidgets.digitalclocklarge", 24, 8, 432, 240);
});
