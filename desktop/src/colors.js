// Purple, blue, green, amber, orange, red, grey.
var COLORS = ["#8b7cf6", "#4ea8de", "#3ecf8e", "#f5b83d", "#f58b3d", "#f2777a", "#9aa0aa"];

function nextColor(color) {
  return COLORS[(COLORS.indexOf(color) + 1) % COLORS.length];
}
