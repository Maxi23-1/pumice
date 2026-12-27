// Runs before the bundle: paints the first frame with the colours of the last session.
try {
  var p = JSON.parse(localStorage.getItem("pumice.paint") || "null");
  if (p) {
    var s = document.createElement("style");
    s.id = "pumice-vars";
    s.textContent = p.css;
    document.head.append(s);
    document.documentElement.dataset.mode = p.mode;
    document.documentElement.dataset.style = p.style;
  } else if (!matchMedia("(prefers-color-scheme: dark)").matches) {
    document.documentElement.dataset.mode = "light";
  }
} catch (e) {}
