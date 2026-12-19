import "../styles/christmas.css";

export function mountChristmas(hero: HTMLElement) {
  const scene = document.createElement("div");
  scene.className = "christmas";
  scene.dataset.meadowKeepOut = "title";
  const greeting = document.createElement("span");
  greeting.className = "visually-hidden";
  greeting.setAttribute("role", "status");
  scene.append(greeting);

  function surprise(kind: string, label: string, message: string) {
    const button = document.createElement("button");
    button.type = "button";
    button.dataset.surprise = kind;
    button.setAttribute("aria-label", label);
    button.setAttribute("aria-pressed", "false");
    button.onclick = () => {
      const on = button.getAttribute("aria-pressed") !== "true";
      button.setAttribute("aria-pressed", String(on));
      greeting.textContent = on ? message : "";
    };
    scene.append(button);
  }

  surprise("gift", "Christmas present", "A snowman popped out of the present. Merry Christmas!");
  surprise("fir", "Christmas tree lights", "The Christmas tree is glowing.");

  const narrow = matchMedia("(max-width: 820px)");
  function place() {
    const foot = narrow.matches && hero.querySelector(".hero-foot");
    if (foot) foot.before(scene);
    else hero.append(scene);
  }
  place();
  narrow.addEventListener("change", place);
  return () => {
    narrow.removeEventListener("change", place);
    scene.remove();
  };
}
