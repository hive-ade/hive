// The mark's rule (section 3.3): no mark inside the window. The base layer still draws the round-1 Anel into the
// title bar's brand and the empty screen's icon; both are hidden by 50-mark.css. Here the title bar's brand keeps
// its accessible name without the picture.
document.querySelectorAll('.titlebar-brand svg').forEach((svg) => { svg.setAttribute('aria-hidden', 'true'); });
