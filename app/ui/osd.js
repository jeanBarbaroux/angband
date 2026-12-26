// Appelé par `osd.rs` ; la première annonce arrive avant que la page soit prête.
function announce(text) {
  document.getElementById("text").textContent = text;
}
if (window.first) announce(window.first);
