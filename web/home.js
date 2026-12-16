// Home-specific presentation and shelf navigation; selection remains in Rust.
import {topLayer} from './navigation.js';
import {syncHomeBackdrop} from './home-backdrop.js';

let selectedGame = null;
let observedShelf = null;
let shelfObserver = null;
let alignmentFrame = 0;
let logoDispatch = null;

// 起音和尾音以毫秒计。减小起音的音高落差，延后泛音，避免连切时产生尖锐的点击声。
const switchPreset = {hz:350, glide:38, attack:7, tail:158, harmonic:0.24, level:0.105};

function renderSwitchTone(rate, {hz, glide, attack, tail, harmonic, level}) {
  const samples = new Float32Array(Math.ceil(rate * tail / 1000));
  for (let i = 0; i < samples.length; i++) {
    const ms = i * 1000 / rate;
    const progress = i / (samples.length - 1);
    const phase = 2 * Math.PI * (hz * ms / 1000 + glide * .009 * (1 - Math.exp(-ms / 9)));
    const onset = 1 - Math.exp(-ms / attack);
    const overtone = 1 - Math.exp(-Math.max(0, ms - attack * 1.8) / attack);
    const fade = Math.cos(progress * Math.PI / 2) ** 2;
    samples[i] = level * fade * (onset * Math.sin(phase) * Math.exp(-2.2 * progress)
      + harmonic * overtone * Math.sin(phase * 2) * Math.exp(-1.8 * progress));
  }
  return samples;
}

let switchAudio;
let switchTone;
function playSwitchTone(volume) {
  if (!volume || !window.AudioContext || document.hidden) return;
  try {
    const ctx = switchAudio ??= new AudioContext({latencyHint:'interactive'});
    if (ctx.state === 'suspended') {
      // 未获播放许可时不堆积音效，避免下一次点击时集中播放。
      ctx.resume().catch(() => {});
      if (ctx.state !== 'running') return;
    }
    if (!switchTone) {
      const samples = renderSwitchTone(ctx.sampleRate, switchPreset);
      switchTone = ctx.createBuffer(1, samples.length, ctx.sampleRate);
      switchTone.copyToChannel(samples, 0);
    }
    const source = ctx.createBufferSource();
    source.buffer = switchTone;
    const gain = ctx.createGain();
    gain.gain.value = volume / 100;
    source.connect(gain);
    gain.connect(ctx.destination);
    source.start();
  } catch {
    // 设备不可用时，首页导航仍需正常响应。
  }
}

function syncTitleLogo(button) {
  if (!button) return;
  const image = button.querySelector('.home-title-logo');
  // 保留文字，直到当前图像真正加载成功；缓存命中与加载失败使用同一规则。
  button.dataset.logoReady = String(!!image?.complete && image.naturalWidth > 0 && image.naturalHeight > 0);
}

const reducedMotion = matchMedia('(prefers-reduced-motion:reduce)');
let detailTransition = null;

const coverFrame = (bounds, radius, shadow) => ({
  transform: `translate(${bounds.left}px, ${bounds.top}px)`,
  width: `${bounds.width}px`, height: `${bounds.height}px`,
  borderRadius: radius, boxShadow: shadow
});

function createCoverFlight(source) {
  const flight = source.cloneNode(true);
  flight.className = 'poster home-detail-flight';
  flight.setAttribute('aria-hidden', 'true');
  flight.inert = true;
  flight.style.background = getComputedStyle(source).background;
  flight.querySelector('img')?.removeAttribute('loading');
  flight.querySelectorAll('.cover-tools,.cover-edit-actions').forEach(node => node.remove());
  document.body.append(flight);
  return flight;
}

export function cancelHomeDetailTransition() {
  const transition = detailTransition;
  if (!transition) return;
  detailTransition = null;
  transition.animations.forEach(animation => animation.cancel());
  transition.flight?.remove();
}

export function captureHomeDetailCover(gameId) {
  if (reducedMotion.matches) return null;
  const source = document.getElementById(`home-game-${gameId}`)?.querySelector('.poster');
  if (!source) return null;
  const bounds = source.getBoundingClientRect();
  if (!bounds.width || !bounds.height) return null;
  return {source, bounds, gameId, radius: getComputedStyle(source).borderRadius};
}

export function syncHomeDetailTransition(origin) {
  const overlay = document.querySelector('.detail-overlay');
  if (detailTransition && (detailTransition.overlay !== overlay || reducedMotion.matches)) {
    cancelHomeDetailTransition();
  }
  if (!origin || !overlay?.animate || reducedMotion.matches ||
      overlay.dataset.detailOrigin !== 'home' || overlay.dataset.detailGame !== origin.gameId) return;
  cancelHomeDetailTransition();
  const transition = {overlay, animations: [], flight: null};
  detailTransition = transition;
  const animate = (node, frames, duration, delay = 0) => {
    const animation = node.animate(frames, {
      duration, delay, easing: 'cubic-bezier(.22,.75,.2,1)', fill: 'both'
    });
    transition.animations.push(animation);
  };
  const home = origin.source.closest('.home-page');
  if (home) animate(home, [{opacity: 1}, {opacity: 0}], 260);
  animate(overlay, [{opacity: 0}, {opacity: 1}], 440);
  const reveal = (selector, duration, delay) => {
    overlay.querySelectorAll(selector).forEach((node, index) => {
      animate(node, [{opacity: 0}, {opacity: 1}], duration, delay + Math.min(index, 3) * 30);
    });
  };
  reveal('.detail-back-row', 340, 60);
  reveal('.detail-summary', 420, 90);
  reveal('.reading-card', 440, 130);
  reveal('.auxiliary-column > .detail-card', 400, 160);

  const cover = overlay.querySelector('.detail-cover');
  const image = origin.source.querySelector('img');
  // A failed or still-loading image uses the normal fade, never a blank flying poster.
  if (cover && (!image || (image.complete && image.naturalWidth))) {
    const target = cover.getBoundingClientRect();
    if (target.width && target.height) {
      const flight = createCoverFlight(origin.source);
      const style = getComputedStyle(cover);
      // Keep the image's aspect ratio while the frame changes shape and crops to the detail cover.
      transition.flight = flight;
      animate(flight, [coverFrame(origin.bounds, origin.radius, 'none'),
        coverFrame(target, style.borderRadius, style.boxShadow)], 560);
      animate(origin.source, [{opacity: 0}, {opacity: 0}], 560);
      animate(cover, [{opacity: 0}, {opacity: 0}], 560);
    }
  }
  Promise.all(transition.animations.map(animation => animation.finished.catch(() => {}))).then(() => {
    if (detailTransition === transition) cancelHomeDetailTransition();
  });
}

export function returnHomeDetail(overlay) {
  const target = document.getElementById(`home-game-${overlay.dataset.detailGame}`)?.querySelector('.poster');
  const home = target?.closest('.home-page') || document.querySelector('.home-page');
  const cover = overlay.querySelector('.detail-cover');
  const opening = detailTransition?.overlay === overlay ? detailTransition : null;
  // Reversing mid-entry starts from the visible cover, without snapping to its destination.
  const source = opening?.flight || cover;
  const from = source?.getBoundingClientRect();
  const to = target?.getBoundingClientRect();
  const sourceStyle = source && getComputedStyle(source);
  const start = from && coverFrame(from, sourceStyle.borderRadius, sourceStyle.boxShadow);
  const homeOpacity = opening && home ? getComputedStyle(home).opacity : 0;
  const overlayOpacity = getComputedStyle(overlay).opacity;
  const content = [...overlay.querySelectorAll('.detail-back-row,.detail-summary,.reading-card,.auxiliary-column > .detail-card,.detail-back-top')]
    .map(node => ({node, opacity: getComputedStyle(node).opacity}));
  const image = source?.querySelector('img');
  const viewport = overlay.querySelector('.detail-scroll')?.getBoundingClientRect();
  // A scrolled-out or unavailable cover should fade normally, not fly through clipped content.
  const visible = from && (!viewport || (from.top >= viewport.top && from.bottom <= viewport.bottom));
  const flight = visible && from.width && from.height && to?.width && to.height &&
    (!image || (image.complete && image.naturalWidth)) ? createCoverFlight(source) : null;
  cancelHomeDetailTransition();
  const transition = {overlay, animations: [], flight};
  detailTransition = transition;
  const animate = (node, frames, duration, delay = 0) => {
    transition.animations.push(node.animate(frames, {
      duration, delay, easing: 'cubic-bezier(.22,.75,.2,1)', fill: 'both'
    }));
  };
  if (home) animate(home, [{opacity: homeOpacity}, {opacity: 1}], 440);
  animate(overlay, [{opacity: overlayOpacity}, {opacity: 0}], 440);
  content.forEach(({node, opacity}) => animate(node, [{opacity}, {opacity: 0}], 260));
  if (flight) {
    const style = getComputedStyle(target);
    animate(flight, [start, coverFrame(to, style.borderRadius, style.boxShadow)], 560);
    animate(target, [{opacity: 0}, {opacity: 0}], 560);
    if (cover) animate(cover, [{opacity: 0}, {opacity: 0}], 560);
  }
  return Promise.all(transition.animations.map(animation => animation.finished.catch(() => {}))).then(() => {
    if (detailTransition === transition) cancelHomeDetailTransition();
  });
}

window.addEventListener('resize', cancelHomeDetailTransition);
document.addEventListener('scroll', event => {
  if (event.target.matches?.('.detail-scroll')) cancelHomeDetailTransition();
}, true);
reducedMotion.addEventListener('change', cancelHomeDetailTransition);

function updateShelfTail(shelf) {
  const last = shelf.lastElementChild;
  if (last?.matches('.home-game')) {
    const width = `${last.getBoundingClientRect().width}px`;
    if (shelf.style.getPropertyValue('--home-last-width') !== width) {
      shelf.style.setProperty('--home-last-width', width);
    }
  }
}

function alignSelection(game, animate) {
  cancelAnimationFrame(alignmentFrame);
  alignmentFrame = 0;
  if (!game) return;
  const shelf = game.parentElement;
  const from = shelf.scrollLeft;
  const started = performance.now();
  const duration = animate && !matchMedia('(prefers-reduced-motion:reduce)').matches
    ? Number(getComputedStyle(shelf).getPropertyValue('--home-motion-ms')) : 0;
  const step = now => {
    alignmentFrame = 0;
    if (!game.isConnected || !game.classList.contains('selected')) return;
    // Earlier posters shrink during the same transition, so follow their live
    // positions rather than scrolling to a stale offset and snapping at the end.
    const inset = parseFloat(getComputedStyle(shelf).paddingLeft) || 0;
    const target = shelf.scrollLeft + game.getBoundingClientRect().left - shelf.getBoundingClientRect().left - inset;
    const progress = duration ? Math.min(1, (now - started) / duration) : 1;
    // Read all geometry before extending the scroll range, avoiding a second
    // forced layout in the same animation frame. The target is in shelf coordinates.
    updateShelfTail(shelf);
    shelf.scrollLeft = from + (target - from) * (1 - (1 - progress) ** 3);
    if (progress < 1) alignmentFrame = requestAnimationFrame(step);
  };
  if (duration) alignmentFrame = requestAnimationFrame(step);
  else step(started);
}

export function syncHomePresentation() {
  const title = document.querySelector('.home-title-button');
  syncTitleLogo(title);
  if (title?.dataset.logoLoad && logoDispatch) {
    const id = title.dataset.logoLoad;
    queueMicrotask(() => {
      if (title.isConnected && title.dataset.logoLoad === id) logoDispatch(id);
    });
  }
  const shelf = document.querySelector('.home-shelf');
  if (shelf !== observedShelf) {
    shelfObserver?.disconnect();
    observedShelf = shelf;
    selectedGame = null;
    if (shelf) shelfObserver?.observe(shelf);
  }
  const game = shelf?.querySelector('.home-game.selected') || null;
  const games = shelf && game !== selectedGame ? [...shelf.children] : [];
  const direction = game && selectedGame?.isConnected
    ? Math.sign(games.indexOf(game) - games.indexOf(selectedGame)) : 0;
  syncHomeBackdrop(document.querySelector('.home-backdrop'), direction);
  if (game !== selectedGame) {
    const animate = !!selectedGame?.isConnected;
    if (animate && game && game.dataset.value !== selectedGame.dataset.value && document.activeElement === game) {
      playSwitchTone(Number(shelf.dataset.switchVolume));
    }
    selectedGame = game;
    alignSelection(game, animate);
  }
  if (shelf) updateShelfTail(shelf);
}

export function installHomeNavigation(dispatch, ready) {
  logoDispatch = id => { if (ready()) dispatch('home-logo-load', id); };
  for (const type of ['load', 'error']) {
    document.addEventListener(type, event => {
      if (event.target.matches?.('.home-title-logo')) syncTitleLogo(event.target.closest('.home-title-button'));
    }, true);
  }
  const select = game => {
    // Focus can be restored during a Rust render, so dispatch after that borrow ends.
    queueMicrotask(() => {
      if (ready() && game?.isConnected && document.activeElement === game) {
        if (game.getAttribute('aria-pressed') !== 'true') dispatch('home-select', game.dataset.value);
      }
    });
  };
  shelfObserver = new ResizeObserver(() => {
    // Responsive heights also transition; follow the moving offset until they settle.
    alignSelection(selectedGame, true);
  });
  if (observedShelf) shelfObserver.observe(observedShelf);
  document.addEventListener('load', event => {
    if (event.target.matches?.('.home-game img') && !alignmentFrame) alignSelection(selectedGame, false);
  }, true);
  document.addEventListener('focusin', event => {
    const game = event.target.closest?.('.home-game');
    if (game) select(game);
  });
  // Focus on click with preventScroll so the browser cannot jump ahead of the shelf animation.
  document.addEventListener('pointerdown', event => {
    if (event.target.closest?.('.home-game')) event.preventDefault();
  });
  document.addEventListener('click', event => {
    const game = event.target.closest?.('.home-game');
    if (event.detail > 0 && game) {
      event.preventDefault();
      event.stopImmediatePropagation();
      if (activeHome() && !game.disabled) {
        game.focus({preventScroll:true});
        select(game);
      }
    }
  }, true);

  const activeHome = () => ready() && topLayer()?.matches('.app-shell') &&
    document.querySelector('.home-page:not([inert])') && !document.querySelector('.home-page')?.closest('[inert]');
  const move = direction => {
    const games = [...document.querySelectorAll('.home-shelf .home-game')];
    // Rapid wheel events can arrive before the focus-triggered render finishes.
    const focused = games.indexOf(document.activeElement);
    const index = Math.max(0, focused < 0 ? games.indexOf(selectedGame) : focused);
    const next = direction === 'first' ? 0 : direction === 'last' ? games.length - 1
      : Math.max(0, Math.min(games.length - 1, index + direction));
    games[next]?.focus({preventScroll:true});
  };
  document.addEventListener('keydown', event => {
    if (event.defaultPrevented || event.isComposing || event.altKey || event.ctrlKey || event.metaKey || !activeHome()) return;
    if (event.target.closest?.('input,textarea,select,[contenteditable="true"]')) return;
    const direction = {ArrowLeft:-1, ArrowRight:1, Home:'first', End:'last'}[event.key];
    if (direction === undefined) return;
    event.preventDefault();
    move(direction);
  });
  let wheelDelta = 0, lastWheelEvent = -Infinity;
  document.addEventListener('wheel', event => {
    if (!activeHome() || !event.target.closest?.('.home-page')) return;
    event.preventDefault();
    const shelf = document.querySelector('.home-shelf');
    if (!shelf) return;
    const now = performance.now();
    const scale = event.deltaMode === 1 ? 24 : event.deltaMode === 2 ? shelf.clientWidth : 1;
    const delta = (event.deltaY || event.deltaX) * scale;
    const direction = Math.sign(delta);
    if (!direction) return;
    if (now - lastWheelEvent > 200 || direction !== Math.sign(wheelDelta)) wheelDelta = 0;
    lastWheelEvent = now;
    wheelDelta += delta;
    if (Math.abs(wheelDelta) < 40) return;
    // Consume each wheel step immediately; a cooldown drops fast consecutive notches.
    move(direction);
    wheelDelta = 0;
  }, {passive:false});
  // WASM 的首屏可能先于监听器安装完成，需为已经渲染的标题补一次同步。
  syncHomePresentation();
}
