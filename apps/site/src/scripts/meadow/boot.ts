import { mountChristmas } from "../christmas";
import { onSeason } from "../siteSeason";
import { resetSunrise, startSunrise } from "./clock";
import { cycleAt, SUNRISE_FROM } from "./cycle";
import { createMeadow } from "./scene";
import { snowfall } from "./snow";

function boot(hero: HTMLElement, winter: boolean, reducedMotion: boolean) {
  const canvas = hero.querySelector<HTMLCanvasElement>("[data-meadow-canvas]");
  const fallback = () => hero.dispatchEvent(new Event("meadow:failed"));
  if (!canvas || !("WebGL2RenderingContext" in window)) {
    fallback();
    return;
  }

  let firstFrame = 0;
  const safety = window.setTimeout(fallback, 1400);
  try {
    const meadow = createMeadow({
      canvas,
      hero,
      winter,
      opening: winter ? [SUNRISE_FROM, cycleAt(0.15)] : undefined,
      reducedMotion,
      restWhenUnfocused: true,
      onFirstFrame() {
        clearTimeout(safety);
        firstFrame = requestAnimationFrame(() => {
          hero.dataset.meadow = "ready";
          startSunrise(hero);
        });
      },
    });
    if (meadow) {
      return {
        measureText: meadow.measureText,
        dispose() {
          clearTimeout(safety);
          cancelAnimationFrame(firstFrame);
          meadow.dispose();
          resetSunrise();
          hero.dataset.meadow = "";
        },
      };
    }
  } catch {
    clearTimeout(safety);
    fallback();
    return;
  }
  clearTimeout(safety);
  fallback();
}

function init(hero: HTMLElement) {
  const motion = matchMedia("(prefers-reduced-motion: reduce)");
  const canvas = hero.querySelector<HTMLCanvasElement>("[data-snow]");
  let flakes: ReturnType<typeof snowfall> | undefined;
  let removeEggs: (() => void) | undefined;
  let scene: ReturnType<typeof boot>;
  let winter: boolean | undefined;
  let intensity = 0;

  function start() {
    scene?.dispose();
    scene = boot(hero, Boolean(winter), motion.matches);
    if (canvas && intensity && !motion.matches) flakes ??= snowfall(hero, canvas);
    flakes?.setIntensity(motion.matches ? 0 : intensity);
  }
  motion.addEventListener("change", start);
  onSeason(({ snow, christmas }) => {
    if (christmas !== Boolean(removeEggs)) {
      removeEggs?.();
      removeEggs = christmas ? mountChristmas(hero) : undefined;
      scene?.measureText();
    }
    intensity = snow;
    if (winter !== (snow > 0)) {
      winter = snow > 0;
      start();
    } else {
      flakes?.setIntensity(motion.matches ? 0 : snow);
    }
  });
}

const hero = document.querySelector<HTMLElement>("[data-meadow]");
if (hero) init(hero);
