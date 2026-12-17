import {syncLibrarySize, installLibrarySize} from "./library-size.js";
import {installSetupScroll, syncSetupSpacers, animateBlockedRow} from './setup-scroll.js';
import {reconcileStageToast} from './stage-toast.js';
import {isCardScrollbar, libraryCardClickTarget} from "./library-card.js";
import { installLibraryReorder } from "./library-reorder.js";
import {detailTagClickTarget, installDetailTagReorder} from './detail-tag-reorder.js';
// Only the DOM / WebAssembly / Tauri transport bridge lives in JavaScript.
// Rendering, app state, event decisions and all application logic live in Rust.
import init, * as ui from './pkg/galgear_ui.js';
import {syncModalBoundary, syncUpdateDialogFocus, topLayer, focusable, focusNode} from './navigation.js';
import {startGamepad} from './gamepad.js';
import {installCoverResolutions, syncCoverResolutions} from './cover-picker.js';
import {installHomeNavigation, syncHomePresentation, captureHomeDetailCover, syncHomeDetailTransition, returnHomeDetail, cancelHomeDetailTransition} from './home.js';

function nativeAssetUrls(text) {
  const convert = window.__TAURI__?.core?.convertFileSrc;
  if (!convert) return text;
  return text.replace(/http:\/\/(galgear-(?:cover|icon|background|logo))\.localhost\//g,
    (_, protocol) => convert('', protocol));
}

let wasmReady = false;
const systemTheme = matchMedia('(prefers-color-scheme: dark)');
systemTheme.addEventListener('change', event => {
  if (wasmReady) ui.system_theme_changed(event.matches);
});
const syncSetupScroll = installSetupScroll((start, count, pinned) => {
  if (wasmReady) ui.setup_viewport(start, count, pinned);
});
window.addEventListener('focus', () => {
  if (wasmReady) ui.detail_files_changed();
});
let previousDialog = false;
let dialogReturnFocus = null;
let toastTimer = null;
let downloadNoticeTimer = null;
let moreObserver = null;
let previousChoice = null;
let choiceScroll = 0;
let revealChoiceOnPaint = false;
let choiceReturnFocus = null;
let restoringScroll = false;
let libraryReturnFocus = null;
let previousLibraryDialog = false;
let previousSetup = null;
let setupReturnFocus = null;
let previousEditor = false;
let previousStartup = false;
let previousContext = false;
let contextReturnId = null;
let editorReturnFocus = null;
let dragPayload = '';
let pendingReorder = null;
let pendingTagReorder = null;
let deferredDragFrame = null;
let pointerDrag = null;
let marqueeDrag = null;
let marqueeFrame = null;
let dragPreview = null;
let suppressCardClickUntil = 0;
let dragHoverTimer = null;
let dragHoverKey = null;
let minimumRequest = '';
let minimumBounds = null;
let minimumPending = false;
let minimumRetry = false;
let observedLibraryGrid = null;
const libraryGridObserver = new ResizeObserver(() => alignLibraryToolbar());
const pagePositions = new Map();
let resetPageScroll = false;
let renderGeneration = 0;

// Keep live inputs, posters and scroll containers across state updates.
// Replacing the root restarted width transitions and made detail images reload.
function renderKey(node) {
  if (node.nodeType !== Node.ELEMENT_NODE) return null;
  return node.id || node.dataset.renderKey ||
    (node.dataset.gameId ? `game:${node.dataset.gameId}` : null) ||
    (node.dataset.action ? `action:${node.dataset.action}:${node.dataset.value || ''}` : null);
}
function compatible(current, next) {
  return current.nodeType === next.nodeType && current.nodeName === next.nodeName &&
    renderKey(current) === renderKey(next);
}
function reconcile(current, next) {
  if (current.nodeType !== Node.ELEMENT_NODE) {
    if (current.nodeValue !== next.nodeValue) current.nodeValue = next.nodeValue;
    return;
  }
  for (const attribute of [...current.attributes]) {
    if (!next.hasAttribute(attribute.name) && attribute.name !== 'style' &&
        !(current instanceof HTMLDetailsElement && attribute.name === 'open') &&
        !(current.matches('.add-menu') && attribute.name === 'data-expanded')) {
      current.removeAttribute(attribute.name);
    }
  }
  for (const attribute of next.attributes) {
    // Reapplying inert during a render would blur a focused menu item before
    // the local hover state is synchronized, collapsing the menu mid-animation.
    if (attribute.name === 'inert' && current.matches('.add-options') &&
        current.closest('.add-menu')?.dataset.expanded === 'true') continue;
    if (current.getAttribute(attribute.name) !== attribute.value) current.setAttribute(attribute.name, attribute.value);
  }
  if (current instanceof HTMLInputElement) {
    // 保存失败时也要把仍有焦点的音量滑块复原到已保存值。
    const syncVolume = current.id === 'switch-volume' && !current.matches(':active') && next.getAttribute('aria-busy') === 'false';
    if ((syncVolume || current !== document.activeElement) && current.value !== next.value) current.value = next.value;
    current.checked = next.checked;
  }
  if (current instanceof HTMLTextAreaElement) {
    if (current !== document.activeElement && current.value !== next.value) current.value = next.value;
    return;
  }
  // Home owns these temporary image layers so ordinary renders cannot cut a fade short.
  if (current.matches('.home-backdrop')) return;
  if (current.matches('.stage-toast-text')) {
    reconcileStageToast(current, next);
    return;
  }
  reconcileChildren(current, next);
  if (current instanceof HTMLSelectElement && current.value !== next.value) current.value = next.value;
}
function reconcileChildren(current, next) {
  let cursor = current.firstChild;
  let keyed = null;
  for (const desired of [...next.childNodes]) {
    let match = cursor;
    if (!match || !compatible(match, desired)) {
      const key = renderKey(desired);
      match = null;
      if (key) {
        // Index only the remaining siblings, once per reorder. Consumed nodes must
        // not be reused when several controls share the same action key.
        if (!keyed) {
          keyed = new Map();
          for (let node = cursor; node; node = node.nextSibling) {
            const nodeKey = renderKey(node);
            if (!nodeKey) continue;
            if (!keyed.has(nodeKey)) keyed.set(nodeKey, new Set());
            keyed.get(nodeKey).add(node);
          }
        }
        for (const candidate of keyed.get(key) || []) {
          if (compatible(candidate, desired)) { match = candidate; break; }
        }
      }
    }
    if (match) {
      keyed?.get(renderKey(match))?.delete(match);
      if (match !== cursor) current.insertBefore(match, cursor);
      reconcile(match, desired);
      cursor = match.nextSibling;
    } else {
      current.insertBefore(desired.cloneNode(true), cursor);
    }
  }
  while (cursor) {
    const obsolete = cursor;
    cursor = cursor.nextSibling;
    obsolete.remove();
  }
}

function alignLibraryToolbar() {
  const page = document.querySelector('.library-page');
  const bar = page?.querySelector('.library-bar');
  const grid = page?.querySelector('.game-grid');
  if (grid !== observedLibraryGrid) {
    libraryGridObserver.disconnect();
    observedLibraryGrid = grid;
    if (grid) libraryGridObserver.observe(grid);
  }
  const layout = syncLibrarySize(page, grid);
  if (!bar) return;
  const card = grid?.querySelector('.game-card');
  if (!card || bar.classList.contains('collection-bar')) {
    bar.style.removeProperty('width');
    return;
  }
  const bounds = grid.getBoundingClientRect();
  // Reordering temporarily hides source cards; use measured slots, not their zero-width boxes.
  const cardWidth = layout?.width ?? card.getBoundingClientRect().width;
  const gap = parseFloat(getComputedStyle(grid).columnGap) || 0;
  // Keep empty column slots after filtering and align the toolbar to the full row.
  const columns = layout?.columns ?? Math.max(1, Math.floor((bounds.width + gap + .5) / (cardWidth + gap)));
  const right = bounds.left + Math.min(bounds.width, columns * cardWidth + (columns - 1) * gap);
  const width = Math.max(0, right - bar.getBoundingClientRect().left);
  const value = `${width}px`;
  if (bar.style.width !== value) bar.style.width = value;
}

function measureLibraryBounds() {
  alignLibraryToolbar();
  const page = document.querySelector('.library-page');
  const bar = page?.querySelector('.library-bar');
  const shell = document.querySelector('.app-shell');
  const pane = document.getElementById('page-scroll');
  if (bar && shell && pane) {
    const style = getComputedStyle(page);
    const cardMinimum = parseFloat(style.getPropertyValue('--library-card-min-width'));
    const gap = parseFloat(style.getPropertyValue('--library-column-gap'));
    const inset = parseFloat(style.getPropertyValue('--library-min-content-inset'));
    const sidebar = pane.getBoundingClientRect().left - shell.getBoundingClientRect().left;
    const gutter = pane.offsetWidth - pane.clientWidth;
    // Use the four-column baseline so enlarging the window never raises its minimum.
    const width = Math.ceil(cardMinimum * 4 + gap * 3 + inset * 2 + sidebar + gutter);
    minimumBounds = { width, height: 640 };
    // Keep bounds available to isolated UI verification without mocking window internals.
    shell.dataset.minimumWidth = String(width);
  }
  // 即使已经离开游戏库，恢复普通窗口时也要补上之前延后的约束。
  syncLibraryBounds();
}

async function syncLibraryBounds() {
  if (!window.__TAURI__?.core || !minimumBounds) return;
  if (minimumPending) { minimumRetry = true; return; }
  const bounds = minimumBounds;
  const key = JSON.stringify(bounds);
  if (key === minimumRequest) return;
  minimumPending = true;
  minimumRetry = false;
  try {
    const applied = await (window.GalGearDiagnostics?.invoke || window.__TAURI__.core.invoke)('set_library_bounds', bounds);
    // false 表示仍在最大化/全屏/最小化，不能缓存成已应用；兼容旧桌面端的 null。
    if (applied !== false) minimumRequest = key;
  } catch (error) {
    minimumRequest = '';
    console.error('Unable to apply library window bounds', error);
  } finally {
    minimumPending = false;
    // 合并在途布局变化，也覆盖恢复窗口发生在上一次响应到达之前的情况。
    if (minimumRetry) syncLibraryBounds();
  }
}

function placeChoice() {
  const menu = document.querySelector('.choice-popup');
  const anchor = menu && document.getElementById(menu.dataset.choiceAnchor);
  if (!anchor) return;
  const box = anchor.getBoundingClientRect();
  // CSS 计算内容固有宽度；flex 容器的 scrollWidth 会在刷新时重复累加留白。
  const availableWidth = Math.max(0, innerWidth - 16);
  const minimumWidth = Math.min(Math.max(box.width, menu.classList.contains('game-menu') ? 340 : 0), availableWidth);
  const limited = menu.classList.contains('setup-menu') || menu.classList.contains('magpie-menu');
  menu.style.minWidth = `${minimumWidth}px`;
  menu.style.maxWidth = `${limited ? Math.max(minimumWidth, Math.min(560, availableWidth)) : availableWidth}px`;
  menu.style.width = menu.classList.contains('setup-candidate-menu') ? `${minimumWidth}px` : 'max-content';
  const width = menu.getBoundingClientRect().width;
  menu.style.maxHeight = `${Math.min(340, innerHeight - 24)}px`;
  const height = menu.getBoundingClientRect().height;
  const below = innerHeight - box.bottom - 12;
  const above = box.top - 12;
  const bottomSide = below >= height || below >= above;
  menu.style.maxHeight = `${Math.max(70, Math.min(height, bottomSide ? below : above))}px`;
  menu.style.left = `${Math.max(8, Math.min(box.left, innerWidth - width - 8))}px`;
  menu.style.top = `${bottomSide ? box.bottom + 6 : Math.max(8, box.top - menu.getBoundingClientRect().height - 6)}px`;
}
function placeTagSearch() {
  const search = document.activeElement?.closest('.tag-search');
  const input = search?.querySelector('input');
  const results = search?.querySelector('.tag-search-results');
  if (!input || !results) return;
  // 固定定位使候选列表脱离弹窗排版，并避免被正文滚动容器裁切。
  const box = input.getBoundingClientRect();
  const width = Math.min(box.width, Math.max(0, innerWidth - 16));
  results.style.width = `${width}px`;
  results.style.left = `${Math.max(8, Math.min(box.left, innerWidth - width - 8))}px`;
  results.style.maxHeight = `${Math.min(240, innerHeight * .35)}px`;
  const height = results.getBoundingClientRect().height;
  const below = innerHeight - box.bottom - 12;
  const above = box.top - 12;
  const bottomSide = below >= height || below >= above;
  results.style.maxHeight = `${Math.max(0, Math.min(height, bottomSide ? below : above))}px`;
  results.style.top = `${bottomSide ? box.bottom + 6 : box.top - results.getBoundingClientRect().height - 6}px`;
}

let detailReturnAnimation = null;
function closeDetail() {
  if (detailReturnAnimation) return;
  const overlay = document.querySelector('.detail-overlay');
  if (!overlay || matchMedia('(prefers-reduced-motion: reduce)').matches || !overlay.animate) {
    cancelHomeDetailTransition();
    ui.dispatch('close-detail', '');
    return;
  }
  overlay.inert = true;
  const gameId = overlay.dataset.detailGame;
  const finished = overlay.dataset.detailOrigin === 'home' ? returnHomeDetail(overlay)
    : overlay.animate([{ transform: 'translateX(0)' }, { transform: 'translateX(100%)' }],
      { duration: 240, easing: 'cubic-bezier(.4,0,.2,1)', fill: 'forwards' }).finished.catch(() => {});
  detailReturnAnimation = finished;
  finished.then(() => {
    if (detailReturnAnimation !== finished) return;
    detailReturnAnimation = null;
    overlay.inert = false;
    if (document.querySelector('.detail-overlay') === overlay && overlay.dataset.detailGame === gameId) {
      ui.dispatch('close-detail', '');
    }
  });
}

let activeThemeTransition = null;
let segmentedAppearanceChange = false;
const initializedSegmentThumbs = new WeakSet();

function syncSegmentedControls(animate = true) {
  for (const group of document.querySelectorAll('.segmented-control')) {
    const selected = group.querySelector('.segment[aria-pressed="true"]');
    const thumb = group.querySelector('.segmented-thumb');
    if (!selected || !thumb) continue;
    const groupBox = group.getBoundingClientRect();
    const selectedBox = selected.getBoundingClientRect();
    const immediate = !animate || !initializedSegmentThumbs.has(thumb);
    if (immediate) thumb.style.transition = 'none';
    thumb.style.width = `${selectedBox.width}px`;
    thumb.style.transform = `translateX(${selectedBox.left - groupBox.left - group.clientLeft}px)`;
    if (immediate) {
      thumb.getBoundingClientRect();
      thumb.style.transition = '';
    }
    initializedSegmentThumbs.add(thumb);
  }
}

function renderFrame(html) {
    restoringScroll = true;
    moreObserver?.disconnect();
    const active = document.activeElement;
    const focusId = active?.id;
    const selection = active?.selectionStart;
    const selectionEnd = active?.selectionEnd;
    const selectionDirection = active?.selectionDirection;
    const focusInChoice = !!active?.closest('.choice-popup') || active?.id === previousChoice;
    choiceScroll = document.querySelector('.choice-list')?.scrollTop || 0;
    const previousChoiceValue = document.querySelector('.choice-option.active')?.dataset.value;
    const currentPage = document.getElementById('page-scroll');
    if (currentPage) pagePositions.set(currentPage.dataset.scrollKey, {
      top: currentPage.scrollTop, left: currentPage.scrollLeft,
      details: [...currentPage.querySelectorAll('details[open]')].map(node => renderKey(node) || node.className)
    });
    const previousBlockTarget = document.querySelector('.setup-block-dialog')?.dataset.target;
    const setupTable = document.getElementById('setup-table-scroll');
    const setupScroll = setupTable ? { top: setupTable.scrollTop, left: setupTable.scrollLeft } : null;
    const treeScroll = document.getElementById('collection-tree')?.scrollTop || 0;
    const treeLeft = document.getElementById('collection-tree')?.scrollLeft || 0;
    const hadTagInput = !!document.getElementById("detail-tag-input");
    const closingTagRemoval = !!document.querySelector('.tag-remove-dialog') && !html.includes('tag-remove-dialog');
    const hasEditor = /class="editor-overlay(?: |")/.test(html);
    if (hasEditor && !previousEditor) editorReturnFocus = active ? {id:active.id,action:active.dataset.action,value:active.dataset.value} : null;
    const editorScroll = document.querySelector('.editor-body')?.scrollTop || 0;
    const hasLibraryDialog = html.includes('class="library-overlay"');
    if (hasLibraryDialog && !previousLibraryDialog) {
      libraryReturnFocus = active ? { id: focusId || active.closest('[data-game-id]')?.querySelector('.game-face')?.id, action: active.dataset.action, value: active.dataset.value } : null;
    }
    const detailsScroll = document.querySelector('.detail-scroll')?.scrollTop || 0;
    const openDetails = [...document.querySelectorAll('details[open]')].filter(node => !currentPage?.contains(node)).map(node => node.className);
    const hasDialog = html.includes('class="detail-overlay');
    const openingDetail = hasDialog && !previousDialog;
    const closingDetail = !hasDialog && previousDialog;
    const template = document.createElement('template');
    template.innerHTML = nativeAssetUrls(html);
    const nextDetail = template.content.querySelector('.detail-overlay');
    const homeCover = openingDetail && nextDetail?.dataset.detailOrigin === 'home'
      ? captureHomeDetailCover(nextDetail.dataset.detailGame) : null;
    if (openingDetail) dialogReturnFocus = nextDetail?.dataset.detailGame;
    reconcileChildren(document.getElementById('app'), template.content);
    syncSetupSpacers(document.getElementById('setup-table-scroll'));
    const shell = document.querySelector('.app-shell');
    if (shell) {
      shell.style.setProperty('--cover-scale', shell.dataset.coverScale);
      shell.style.setProperty('--ui-font', `${shell.dataset.fontSize}px`);
    }
    document.querySelectorAll('[data-game-id]').forEach(card => { card.draggable = false; });
    for (const node of document.querySelectorAll('details')) if (!node.closest('#page-scroll') && openDetails.includes(node.className)) node.open = true;
    const language = document.querySelector('.app-shell')?.getAttribute('lang');
    if (language) document.documentElement.lang = language;
    const pane = document.getElementById('page-scroll');
    const pagePosition = pane && pagePositions.get(pane.dataset.scrollKey);
    if (pane && pagePosition) {
      for (const node of pane.querySelectorAll('details')) node.open = pagePosition.details.includes(renderKey(node) || node.className);
    }
    const pageTop = resetPageScroll ? 0 : pagePosition?.top || 0;
    const pageLeft = resetPageScroll ? 0 : pagePosition?.left || 0;
    resetPageScroll = false;
    if (pane) { pane.scrollTop = pageTop; pane.scrollLeft = pageLeft; }
    const restoreSetupScroll = () => {
      const table = document.getElementById('setup-table-scroll');
      if (table && setupScroll) { table.scrollTop = setupScroll.top; table.scrollLeft = setupScroll.left; }
    };
    restoreSetupScroll();
    const tree = document.getElementById('collection-tree');
    if (tree) { tree.scrollTop = treeScroll; tree.scrollLeft = treeLeft; }
    const details = document.querySelector('.detail-scroll');
    if (details) details.scrollTop = detailsScroll;
    if (hasDialog && !previousDialog) document.getElementById('close-detail')?.focus({preventScroll:true});
    else if (!closingDetail && focusId) {
      const next = document.getElementById(focusId);
      // A retained input already owns its caret and IME composition session.
      if (next && next !== active) {
        next.focus({ preventScroll: true });
        if (typeof selection === 'number' && next.setSelectionRange) {
          next.setSelectionRange(selection, selectionEnd ?? selection, selectionDirection ?? 'none');
        }
      }
    }
    previousDialog = hasDialog;
    // Removing an earlier chip moves retained siblings; browsers blur a focused moved node.
    if (!closingDetail && active?.matches('.detail-tag-chip button') && active.isConnected &&
        document.activeElement !== active && !active.disabled) active.focus({preventScroll:true});
    const choice = document.querySelector('.choice-popup');
    const choiceId = choice?.dataset.choiceAnchor || null;
    if (choice) {
      placeChoice();
      const list = document.getElementById('choice-list');
      if (list) list.scrollTop = choiceId === previousChoice ? choiceScroll : 0;
      if (choiceId !== previousChoice) (document.getElementById('choice-query') || list)?.focus({ preventScroll: true });
      const activeOption = document.querySelector('.choice-option.active');
      // Background paints preserve wheel scrolling; only navigation reveals the active item.
      if (revealChoiceOnPaint || choiceId !== previousChoice || activeOption?.dataset.value !== previousChoiceValue) {
        activeOption?.scrollIntoView({ block: 'nearest' });
      }
    } else if (previousChoice && focusInChoice) choiceReturnFocus = previousChoice;
    if (!choice && choiceReturnFocus) {
      if (focusId && !['choice-list', 'choice-query', choiceReturnFocus].includes(focusId)) choiceReturnFocus = null;
      const trigger = choiceReturnFocus && document.getElementById(choiceReturnFocus);
      if (trigger && !trigger.disabled) { trigger.focus({ preventScroll: true }); choiceReturnFocus = null; }
      else if (!trigger) choiceReturnFocus = null;
    }
    previousChoice = choiceId;
    placeTagSearch();
    document.querySelectorAll('.sidebar,.page-scroll,.detail-overlay').forEach(node => {
      node.inert = hasEditor || (node.matches('.detail-overlay') && !!detailReturnAnimation);
    });
    const editorBody = document.querySelector('.editor-body');
    if (editorBody) editorBody.scrollTop = editorScroll;
    const tagInput = document.getElementById("detail-tag-input");
    if (tagInput && !hadTagInput) { tagInput.focus({preventScroll:true}); tagInput.select(); }
    if (!tagInput && hadTagInput) document.querySelector('[data-action="detail-tag-add"]')?.focus({preventScroll:true});
    if (hasEditor && !previousEditor) document.querySelector('.editor-body input,.editor-body textarea,.editor-dialog button')?.focus({preventScroll:true});
    else if (!hasEditor && previousEditor && editorReturnFocus) {
      let target = document.getElementById(editorReturnFocus.id) || [...document.querySelectorAll('[data-action]')].find(node=>node.dataset.action===editorReturnFocus.action && node.dataset.value===editorReturnFocus.value);
      if (closingTagRemoval && (!target || target.disabled)) {
        target = [...document.querySelectorAll('.hero-tags [data-action="detail-tag"]')].find(node => node.dataset.value !== editorReturnFocus.value) || document.getElementById('close-detail');
      }
      target?.focus({preventScroll:true});
    }
    if (details) details.scrollTop = detailsScroll;
    previousEditor = hasEditor;
    const setup = document.querySelector('.setup-dialog');
    const setupKey = setup?.dataset.renderKey || null;
    if (setupKey && !previousSetup) setupReturnFocus = active ? {node:active, id:active.id, action:active.dataset.action, value:active.dataset.value} : null;
    document.querySelectorAll('.sidebar,.page-scroll,.detail-overlay,.editor-overlay,.library-overlay').forEach(node => {
      node.inert = !!setup || (node.matches('.sidebar,.page-scroll,.detail-overlay') && (hasEditor || (node.matches('.detail-overlay') && !!detailReturnAnimation)));
    });
    if (setupKey && setupKey !== previousSetup) setup.querySelector('.choice-trigger')?.focus({ preventScroll: true });
    else if (!setupKey && previousSetup) {
      const origin = setupReturnFocus;
      const target = (origin?.node.isConnected && origin.node) ||
        (origin?.id && document.getElementById(origin.id)) ||
        (origin?.action && [...document.querySelectorAll('[data-action]')].find(node => node.dataset.action === origin.action && node.dataset.value === origin.value)) ||
        document.querySelector('.detail-edit-toggle');
      target?.focus({ preventScroll: true });
      setupReturnFocus = null;
    }
    const blockDialog = document.querySelector('.setup-block-dialog');
    if (setup) setup.inert = !!blockDialog;
    if (blockDialog && !previousBlockTarget) {
      blockDialog.querySelector('[data-action="setup-block-cancel"]').focus({preventScroll:true});
    } else if (previousBlockTarget && !blockDialog && setup) {
      const origin = [...setup.querySelectorAll('.setup-block-folder')].find(b => b.dataset.value === previousBlockTarget);
      (origin && !origin.disabled ? origin : setup.querySelector('#setup-close'))?.focus({preventScroll:true});
    }
    previousSetup = setupKey;
    const context = document.querySelector('.game-context-menu');
    if (context) {
      const box=context.getBoundingClientRect();
      context.style.left=`${Math.max(8,Math.min(Number(context.dataset.contextX),innerWidth-box.width-8))}px`;
      context.style.top=`${Math.max(8,Math.min(Number(context.dataset.contextY),innerHeight-box.height-8))}px`;
      if(!previousContext) {contextReturnId=active?.closest('[data-game-id]')?.dataset.gameId;context.querySelector('button')?.focus({preventScroll:true});}
      previousContext=true;
    } else if(previousContext) {
      if(contextReturnId)document.getElementById(`game-${contextReturnId}`)?.focus({preventScroll:true});
      previousContext=false;contextReturnId=null;
    }
    syncModalBoundary();
    // Nested launcher selection must restore focus after the settings dialog stops being inert.
    if (hasLibraryDialog && !previousLibraryDialog) (document.getElementById('folder-name') || document.getElementById('folder-query') || document.getElementById('tag-query') || document.getElementById('game-query') || document.getElementById('library-dialog-close'))?.focus({preventScroll:true});
    else if (!hasLibraryDialog && previousLibraryDialog) {
      const origin=libraryReturnFocus;
      const target=(origin?.id && document.getElementById(origin.id)) || [...document.querySelectorAll('[data-action]')].find(node=>node.dataset.action===origin?.action && node.dataset.value===origin?.value) || document.querySelector('.collection-bar [data-action=folder-new]');
      target?.focus({ preventScroll: true });
    }
    previousLibraryDialog = hasLibraryDialog;
    const launcherDialog = document.querySelector('.launcher-dialog');
    if (launcherDialog && (!launcherDialog.contains(document.activeElement) || document.activeElement === launcherDialog)) {
      (launcherDialog.querySelector('[aria-pressed="true"]:not(:disabled)') || launcherDialog.querySelector('button:not(:disabled)') || launcherDialog).focus({preventScroll:true});
    }
    const shortcutDialog = document.querySelector('.shortcut-dialog');
    if (shortcutDialog && !shortcutReturnFocus) {
      shortcutReturnFocus = shortcutDialog.dataset.shortcutField;
      document.getElementById('shortcut-capture')?.focus({preventScroll:true});
    } else if (!shortcutDialog && shortcutReturnFocus) {
      document.getElementById(shortcutReturnFocus)?.focus({preventScroll:true});
      shortcutReturnFocus = null;
    }
    document.querySelectorAll('.add-menu').forEach(menu => setAddMenuExpanded(menu, menu.dataset.expanded === 'true'));
    const saveDialog = document.querySelector('.snapshot-delete-dialog') || document.querySelector('.restore-dialog') || document.querySelector('.archive-dialog');
    const importDialog = document.querySelector('.import-dialog');
    if (importDialog && !importDialog.contains(document.activeElement)) (importDialog.querySelector('[data-action="import-confirm"]:not(:disabled)') || importDialog.querySelector('button:not(:disabled)'))?.focus({preventScroll:true});
    if (saveDialog && !saveDialog.contains(document.activeElement)) saveDialog.querySelector('button:not(:disabled)')?.focus({preventScroll:true});
    if (detailReturnAnimation) document.querySelector('.detail-overlay')?.setAttribute('inert', '');
    // The underlying page must leave inert before its focus can be restored.
    if (closingDetail) {
      (document.getElementById(`home-game-${dialogReturnFocus}`) || document.getElementById(`game-${dialogReturnFocus}`))?.focus({ preventScroll: true });
    }
    syncUpdateDialogFocus(active);
    const startupDialog = document.querySelector('.startup-dialog');
    if (startupDialog && !startupDialog.contains(document.activeElement)) {
      startupDialog.querySelector('button:not(:disabled)')?.focus({preventScroll:true});
    } else if (!startupDialog && previousStartup) {
      focusable()[0]?.focus({preventScroll:true});
    }
    previousStartup = !!startupDialog;
    const volume = document.getElementById('switch-volume');
    if (volume) volume.nextElementSibling.value = volume.value + '%';
    syncHomePresentation();
    syncCoverResolutions();
    syncHomeDetailTransition(homeCover);
    measureLibraryBounds();
    syncSegmentedControls();
    if (pane) { pane.scrollTop = pageTop; pane.scrollLeft = pageLeft; }
    restoreSetupScroll();
    syncSetupScroll();
    requestAnimationFrame(() => { restoringScroll = false; });
    const more = document.querySelector('[data-action="load-more"]');
    if (more && !hasDialog) {
      moreObserver = new IntersectionObserver(entries => {
        if (entries.some(e => e.isIntersecting) && wasmReady) {
          moreObserver.disconnect();
          ui.dispatch('load-more', '');
        }
      }, { root: document.getElementById('page-scroll'), rootMargin: '300px' });
      moreObserver.observe(more);
    }
    const overlay = setup ? 'setup'
      : hasEditor || hasLibraryDialog || startupDialog ? 'dialog'
      : hasDialog ? 'detail' : 'none';
    window.GalGearDiagnostics?.viewApplied(pane?.dataset.scrollKey, overlay);
    const page = document.querySelector('.library-page[data-matched]');
    const snapshot = page && `library_view page=${pane?.dataset.scrollKey?.split(':')[0]} matched=${page.dataset.matched} filtered=${page.dataset.filtered}`;
    if (snapshot && snapshot !== lastLibraryView) window.GalGearBridge.scan_event(snapshot);
    lastLibraryView = snapshot;
}

let lastLibraryView;
let latestScan = 0;
window.GalGearBridge = {
  scan_event(detail) {
    window.GalGearDiagnostics?.scan?.(latestScan, detail);
  },
  local_date_time(seconds) {
    const date = new Date(seconds * 1000);
    if (!Number.isFinite(date.getTime())) return '';
    return `${this.local_date(seconds)} ${String(date.getHours()).padStart(2, '0')}:${String(date.getMinutes()).padStart(2, '0')}`;
  },
  local_date(seconds) {
    const date = new Date(seconds * 1000);
    if (!Number.isFinite(date.getTime())) return '';
    return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
  },
  local_today() {
    return this.local_date(Date.now() / 1000);
  },
  schedule_toast_expiry(token, milliseconds) {
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => ui.expire_toast(token), milliseconds);
  },
  schedule_download_notice_expiry(token, milliseconds) {
    clearTimeout(downloadNoticeTimer);
    downloadNoticeTimer = setTimeout(() => ui.expire_download_notice(token), milliseconds);
  },
  reset_scroll() {
    // Apply explicit resets to the incoming view after its content is reconciled.
    resetPageScroll = true;
  },
  render(html) {
    const generation = ++renderGeneration;
    // A queued theme snapshot must never apply HTML older than a subsequent render.
    activeThemeTransition?.skipTransition();
    activeThemeTransition = null;
    if (detailTagReorder.deferRender(html)) return;
    if (marqueeDrag) { deferredDragFrame = html; return; }
    if (dragPayload) {
      // Expanding a drop target must not replace the card that owns the native drag.
      deferredDragFrame = html;
      const parsed = new DOMParser().parseFromString(html, 'text/html');
      const next = parsed.querySelector('.collections-nav');
      const current = document.querySelector('.collections-nav');
      if (next && current) {
        const oldTree = current.querySelector('.collection-tree');
        const top = oldTree?.scrollTop || 0, left = oldTree?.scrollLeft || 0;
        current.replaceWith(next);
        const newTree = next.querySelector('.collection-tree');
        if (newTree) { newTree.scrollTop = top; newTree.scrollLeft = left; }
      }
      return;
    }
    const theme = /data-theme="(light|dark)"/.exec(html)?.[1];
    const colorTheme = /data-color-theme="(pink|white-pink|white)"/.exec(html)?.[1];
    const previous = document.documentElement.dataset.theme;
    const previousColorTheme = document.documentElement.dataset.colorTheme;
    const apply = () => {
      if (generation !== renderGeneration) return;
      if (theme) document.documentElement.dataset.theme = theme;
      if (colorTheme) document.documentElement.dataset.colorTheme = colorTheme;
      renderFrame(html);
    };
    if (!previous || !theme || (previous === theme && previousColorTheme === colorTheme) || matchMedia('(prefers-reduced-motion: reduce)').matches) { apply(); return; }
    // Keep the live selection background visible while a settings segment moves.
    if (segmentedAppearanceChange) {
      segmentedAppearanceChange = false;
      document.querySelector('.theme-fallback')?.remove();
      apply();
      return;
    }
    if (typeof document.startViewTransition === 'function') {
      const transition = document.startViewTransition(apply);
      activeThemeTransition = transition;
      transition.ready.catch(() => {});
      transition.finished.catch(() => {}).finally(() => { if (activeThemeTransition === transition) activeThemeTransition = null; });
    } else {
      document.querySelector('.theme-fallback')?.remove();
      const old = document.querySelector('.app-shell')?.cloneNode(true);
      const positions = ['.page-scroll', '.detail-scroll'].map(selector => [selector, document.querySelector(selector)?.scrollTop || 0]);
      if (old) {
        old.classList.add('theme-fallback'); old.setAttribute('aria-hidden', 'true'); old.inert = true;
      }
      apply();
      if (old) { document.body.append(old); for (const [selector, top] of positions) { const pane = old.querySelector(selector); if (pane) pane.scrollTop = top; } old.addEventListener('animationend', () => old.remove(), { once: true }); setTimeout(() => old.remove(), 600); }
    }
  },
  report_panic(message) {
    if (window.GalGearDiagnostics) window.GalGearDiagnostics.panic(message);
    else console.error(message);
  },
  async request(id, command, payload) {
    const reorder = command === "reorder_games" ? pendingReorder : null;
    if (reorder) reorder.started = true;
    const tagReorder = command === 'edit_tags' ? pendingTagReorder : null;
    if (tagReorder) tagReorder.started = true;
    try {
      if (!window.__TAURI__?.core) throw { key: 'error.desktop', args: {} };
      const args = JSON.parse(payload);
      const result = await (window.GalGearDiagnostics?.invoke || window.__TAURI__.core.invoke)(command, args);
      if (command === 'scan_library') {
        latestScan = result?.scan_id ?? 0;
        lastLibraryView = null;
      }
      const resolve = () => ui.resolve(id, true, JSON.stringify(result ?? null));
      if (command === 'change_blocked_folders' && args.change?.action === 'block') {
        await animateBlockedRow(args.change.id, resolve);
      } else resolve();
    } catch (error) {
      // Bootstrap may call synchronously during wasm initialization.
      const payload = error && typeof error === 'object' && 'key' in error
        ? JSON.stringify(error) : String(error);
      queueMicrotask(() => ui.resolve(id, false, payload));
    } finally {
      reorder?.resolve();
      if (reorder && pendingReorder === reorder) pendingReorder = null;
      tagReorder?.resolve();
      if (tagReorder && pendingTagReorder === tagReorder) pendingTagReorder = null;
    }
  }
};

document.addEventListener('click', event => {
  if (!wasmReady) return;
  if (performance.now() < suppressCardClickUntil) { event.preventDefault(); event.stopPropagation(); return; }
  if (document.querySelector('.game-context-menu') && !event.target.closest('.game-context-menu')) ui.dispatch('context-close','');
  const element = detailTagClickTarget(event) || libraryCardClickTarget(event);
  if (['toggle-theme', 'set-theme', 'set-color-theme'].includes(element?.dataset.action)) {
    segmentedAppearanceChange = !!element.closest('.segmented-control');
    document.documentElement.style.setProperty('--theme-x', `${event.clientX || element.getBoundingClientRect().x + element.clientWidth / 2}px`);
    document.documentElement.style.setProperty('--theme-y', `${event.clientY || element.getBoundingClientRect().y + element.clientHeight / 2}px`);
  }
  if (document.querySelector('.choice-popup') && !event.target.closest('.choice-popup,.choice-trigger')) ui.dispatch('choice-close', '');
  if (!element || element.disabled || element.getAttribute('aria-disabled') === 'true') return;
  event.preventDefault();
  const addMenu = element.closest('.add-menu');
  if (addMenu) setAddMenuExpanded(addMenu, false);
  if (element.dataset.action === 'close-detail') { closeDetail(); return; }
  if (element.dataset.action === 'detail-top') {
    document.querySelector('.detail-scroll')?.scrollTo({ top: 0, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth' });
    return;
  }
  ui.dispatch(element.dataset.action, element.dataset.value || '');
  const filterField = {
    'tag-filter': 'tag-query',
    'tag-filter-remove': 'tag-query',
    'brand-filter': 'brand-query',
    'brand-filter-remove': 'brand-query'
  }[element.dataset.action];
  if (filterField) {
    focusNode(document.getElementById(filterField));
  }
});
function setAddMenuExpanded(menu, expanded) {
  menu.dataset.expanded = String(expanded);
  menu.querySelector('.add-trigger').setAttribute('aria-expanded', String(expanded));
  menu.querySelector('.add-options').inert = !expanded;
}
document.addEventListener('pointerover', event => {
  const menu = event.target.closest?.('.add-menu');
  if (menu && event.pointerType !== 'touch' && !menu.contains(event.relatedTarget)) setAddMenuExpanded(menu, true);
});
document.addEventListener('pointerout', event => {
  const menu = event.target.closest?.('.add-menu');
  if (menu && !menu.contains(event.relatedTarget)) setAddMenuExpanded(menu, false);
});
document.addEventListener('click', event => {
  const trigger = event.target.closest?.('.add-trigger');
  if (trigger) {
    const menu = trigger.closest('.add-menu');
    setAddMenuExpanded(menu, menu.dataset.expanded !== 'true');
  } else {
    const menu = document.querySelector('.add-menu[data-expanded=true]');
    if (menu && !menu.contains(event.target)) setAddMenuExpanded(menu, false);
  }
});
document.addEventListener('focusin', event => {
  const trigger = event.target.closest?.('.add-trigger');
  if (trigger?.matches(':focus-visible')) setAddMenuExpanded(trigger.closest('.add-menu'), true);
});
document.addEventListener('focusout', event => {
  const menu = event.target.closest?.('.add-menu');
  if (menu && !menu.contains(event.relatedTarget)) setAddMenuExpanded(menu, false);
});
document.addEventListener('input', event => {
  if (event.target.id === 'switch-volume') event.target.nextElementSibling.value = event.target.value + '%';
  if (event.target.id === 'detail-tag-input') event.target.closest('.tag-input-wrap').dataset.value = event.target.value;
  if (wasmReady && !event.isComposing && event.target.dataset.input) ui.input_changed(event.target.dataset.input, event.target.value);
});
document.addEventListener('compositionend', event => {
  if (wasmReady && event.target.dataset.input) ui.input_changed(event.target.dataset.input, event.target.value);
});
document.addEventListener('change', event => {
  if (wasmReady && event.target.dataset.select) ui.dispatch(event.target.dataset.select, event.target.value);
});
let shortcutReturnFocus = null;
document.addEventListener('click', event => {
  if (event.target.closest('[data-action="shortcut-reset"]')) document.getElementById('shortcut-capture')?.focus({preventScroll:true});
});
document.addEventListener('keydown', event => {
  if (event.target.id === 'detail-tag-input' && !event.isComposing && event.keyCode !== 229 && ['Enter', 'Escape'].includes(event.key)) {
    event.preventDefault();
    ui.dispatch(event.key === 'Enter' ? 'detail-tag-save' : 'detail-tag-cancel', '');
    return;
  }

  const recorder = document.querySelector('.shortcut-dialog');
  if (wasmReady && recorder) {
    if (event.key === 'Escape' && !event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey) {
      event.preventDefault(); event.stopImmediatePropagation(); ui.dispatch('shortcut-cancel', ''); return;
    }
    const navigation = event.key === 'Tab' && !event.ctrlKey && !event.altKey && !event.metaKey;
    const buttonAction = event.target.closest('button') && ['Enter', ' '].includes(event.key) && !event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey;
    if (!navigation && !buttonAction) {
      event.preventDefault(); event.stopImmediatePropagation();
      if (!event.repeat && !event.isComposing && event.keyCode !== 229) ui.dispatch('shortcut-pressed', JSON.stringify({code:event.code,ctrl:event.ctrlKey,alt:event.altKey,shift:event.shiftKey,meta:event.metaKey}));
      return;
    }
  }
  const addMenu = document.querySelector('.add-menu[data-expanded=true]');
  if (event.key === 'Escape' && addMenu) {
    addMenu.querySelector('.add-trigger').focus({preventScroll:true});
    setAddMenuExpanded(addMenu, false);
    event.preventDefault();
    return;
  }
  if (wasmReady && event.target.matches('.segmented-control > .segment') &&
      ['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) {
    const options = [...event.target.parentElement.querySelectorAll('.segment:not(:disabled)')];
    const current = options.indexOf(event.target);
    const index = event.key === 'Home' ? 0 : event.key === 'End' ? options.length - 1
      : (current + (event.key === 'ArrowRight' ? 1 : -1) + options.length) % options.length;
    event.preventDefault();
    options[index]?.focus({ preventScroll: true });
    options[index]?.click();
    return;
  }
  if (!wasmReady || event.isComposing || event.keyCode === 229) return;
  if (event.target.matches('.setup-path, .configuration-executable') && ['Enter', ' '].includes(event.key)
      && !event.ctrlKey && !event.metaKey && !event.altKey) {
    event.preventDefault();
    if (!event.repeat && event.target.getAttribute('aria-disabled') !== 'true') {
      event.target.click();
    }
    return;
  }
  const tagResults = event.target.closest('.tag-search')?.querySelector('.tag-search-results');
  if (tagResults && ['ArrowDown', 'ArrowUp'].includes(event.key)) {
    const options = [...tagResults.querySelectorAll('button')];
    if (options.length === 0) return;
    const current = options.indexOf(document.activeElement);
    const index = current < 0 ? (event.key === 'ArrowDown' ? 0 : options.length - 1)
      : (current + (event.key === 'ArrowDown' ? 1 : -1) + options.length) % options.length;
    focusNode(options[index]);
    event.preventDefault();
    return;
  }
  if (event.key === 'Escape' && marqueeDrag) { finishMarquee(false); event.preventDefault(); return; }
  if (event.key === 'Escape' && pointerDrag) { finishPointerDrag(); event.preventDefault(); return; }
  const context=event.target.closest('.game-context-menu');
  if(context && ['ArrowDown','ArrowUp','Home','End'].includes(event.key)) {
    const nodes=[...context.querySelectorAll(':scope>button:not(:disabled)')];
    const current=nodes.indexOf(document.activeElement);
    const index=event.key==='Home'?0:event.key==='End'?nodes.length-1:(current+(event.key==='ArrowDown'?1:-1)+nodes.length)%nodes.length;
    nodes[index]?.focus({preventScroll:true});event.preventDefault();return;
  }
  const choice = event.target.closest('.choice-popup,.choice-trigger');
  if (choice) {
    // Home/End must also reveal an unchanged active item after manual scrolling.
    revealChoiceOnPaint = ['ArrowDown', 'ArrowUp', 'Home', 'End', 'PageDown', 'PageUp'].includes(event.key);
    const handled = ui.choice_key(choice.dataset.choiceAnchor || choice.id, event.key);
    revealChoiceOnPaint = false;
    if (handled) { event.preventDefault(); return; }
  }
  if (event.key === 'Escape') {
    const action = document.querySelector('.update-dialog') ? 'update-cancel' : document.querySelector('.tag-remove-dialog') ? 'detail-tag-remove-cancel' : document.querySelector('.snapshot-delete-dialog') ? 'cancel-action' : document.querySelector('.setup-overlay') ? 'setup-defer-all' : document.querySelector('.ai-summary-dialog') ? 'summary-close' : document.querySelector('.launcher-dialog') ? 'launcher-close' : document.querySelector('.library-overlay') ? 'library-close' : document.querySelector('.restore-dialog') ? 'close-history' : document.querySelector('.archive-dialog') ? 'close-archive' : document.querySelector('.editor-overlay') ? 'editor-close' : document.querySelector('.game-context-menu') ? 'context-close' : document.querySelector('.reference-detail.editing') ? 'detail-cancel' : 'close-detail';
    if (action === 'close-detail') closeDetail();
    else ui.dispatch(action, '');
    event.preventDefault();
  }
  if (event.key === 'Enter' && event.target.id === 'folder-name') { event.preventDefault(); ui.dispatch('folder-save', ''); }
  if (event.key === 'Enter' && event.target.dataset.input?.startsWith('setup-query:')) { event.preventDefault(); ui.dispatch('setup-search', event.target.dataset.input.slice('setup-query:'.length)); }
  if (event.key === 'Enter' && event.target.id === 'metadata-query') { event.preventDefault(); document.querySelector('[data-action="metadata-search"]:not(:disabled)')?.click(); }
  if (event.key === 'Enter' && event.target.id === 'cover-query') { event.preventDefault(); document.querySelector('[data-action="cover-search"]:not(:disabled)')?.click(); }
  if (document.querySelector('.setup-overlay') && (event.ctrlKey || event.metaKey) && ['s','Enter'].includes(event.key)) { event.preventDefault(); ui.dispatch('setup-save',''); return; }
  if ((event.ctrlKey || event.metaKey) && ['s','Enter'].includes(event.key) && document.querySelector('.reference-detail.editing')) { event.preventDefault(); ui.dispatch('detail-save',''); }
  if (event.key === 'Enter' && event.target.id === 'library-path') ui.dispatch('add-folder', '');
  if (event.key === 'Tab' && topLayer() && !topLayer().matches('.app-shell')) {
    const nodes = focusable();
    const first = nodes[0], last = nodes[nodes.length - 1];
    if (event.shiftKey && (document.activeElement === first || !nodes.includes(document.activeElement))) { last?.focus({preventScroll:true}); event.preventDefault(); }
    else if (!event.shiftKey && (document.activeElement === last || !nodes.includes(document.activeElement))) { first?.focus({preventScroll:true}); event.preventDefault(); }
  }
});

window.addEventListener('resize', placeChoice);
window.addEventListener('resize', placeTagSearch);
document.addEventListener('focusin', placeTagSearch);
document.addEventListener('scroll', event => {
  if (event.target.matches?.('.library-dialog-body')) placeTagSearch();
}, true);
window.addEventListener('resize', measureLibraryBounds);
window.addEventListener('resize', () => syncSegmentedControls(false));
document.fonts.ready.then(measureLibraryBounds);
document.fonts.ready.then(() => syncSegmentedControls(false));

function markDropTarget(target) {
  document.querySelectorAll('.drop-target').forEach(e => e.classList.remove('drop-target'));
  if (!target) { clearTimeout(dragHoverTimer); dragHoverKey = null; return; }
  target.classList.add('drop-target');
  const key = target.dataset.dropFolder || 'root';
  if (key !== dragHoverKey) {
    clearTimeout(dragHoverTimer); dragHoverKey = key;
    dragHoverTimer = setTimeout(() => ui.dispatch('folder-hover', target.dataset.dropFolder || ''), 550);
  }
}
function finishPointerDrag() {
  if (pointerDrag) document.getSelection()?.removeAllRanges();
  if (pointerDrag?.source.hasPointerCapture(pointerDrag.id)) pointerDrag.source.releasePointerCapture(pointerDrag.id);
  pointerDrag = null;
  dragPreview?.remove(); dragPreview = null;
  clearTimeout(dragHoverTimer); dragHoverKey = null; dragPayload = '';
  document.querySelectorAll('.drop-target').forEach(e => e.classList.remove('drop-target'));
  if (deferredDragFrame) { const frame = deferredDragFrame; deferredDragFrame = null; window.GalGearBridge.render(frame); }
}
document.addEventListener('contextmenu', event => {
  const card=event.target.closest('[data-game-id]');
  if (!wasmReady || !card || document.querySelector('.library-overlay,.detail-overlay')) return;
  event.preventDefault();finishPointerDrag();ui.game_context(card.dataset.gameId,event.clientX,event.clientY);
});
document.addEventListener('keydown',event=> {
  const card=event.target.closest('[data-game-id]');
  if (wasmReady && card && (event.key==='ContextMenu' || event.shiftKey && event.key==='F10')) {
    event.preventDefault();const box=card.getBoundingClientRect();ui.game_context(card.dataset.gameId,box.left+20,box.top+20);
  }
});

const selectionCards = '.game-card[data-game-id],.folder-card[data-folder-id]';
function selectionKey(card) {
  return card.dataset.folderId === undefined ? `game:${card.dataset.gameId}` : `folder:${card.dataset.folderId}`;
}
function commitMarquee(keys) {
  const selection = { games: [], folders: [] };
  for (const key of keys) {
    if (key.startsWith('folder:')) selection.folders.push(key.slice(7));
    else selection.games.push(key.slice(5));
  }
  ui.library_marquee(JSON.stringify(selection), false);
}
function paintMarquee() {
  const drag=marqueeDrag;if (!drag || !drag.active) return;
  const pane=drag.pane;const paneBox=pane.getBoundingClientRect();
  if (drag.y>paneBox.bottom-28) pane.scrollTop+=12;
  else if (drag.y<paneBox.top+28) pane.scrollTop-=12;
  const currentY=drag.y+pane.scrollTop;
  const left=Math.min(drag.startX,drag.x),right=Math.max(drag.startX,drag.x);
  const top=Math.min(drag.startY,currentY),bottom=Math.max(drag.startY,currentY);
  Object.assign(drag.box.style,{left:`${left}px`,top:`${top-pane.scrollTop}px`,width:`${right-left}px`,height:`${bottom-top}px`});
  drag.ids=new Set(drag.initial);
  for(const card of drag.scope.querySelectorAll(selectionCards)) {
    const bounds=card.getBoundingClientRect();
    const intersects=bounds.left<right && bounds.right>left && bounds.top+pane.scrollTop<bottom && bounds.bottom+pane.scrollTop>top;
    const key=selectionKey(card);
    if(intersects) drag.ids.add(key);
    const selected=drag.ids.has(key);
    card.classList.toggle('is-selected',selected);
    card.querySelector('.game-face,.folder-face')?.setAttribute('aria-pressed',String(selected));
    const check=card.querySelector('.selection-check');
    if(check) check.innerHTML=selected ? '<svg class="icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m5 12 4 4L19 6"/></svg>' : '';
  }
  marqueeFrame=requestAnimationFrame(paintMarquee);
}
function finishMarquee(commit=true) {
  if(!marqueeDrag)return;
  if(commit && marqueeDrag.active) {
    cancelAnimationFrame(marqueeFrame);
    paintMarquee();
  }
  const drag=marqueeDrag;marqueeDrag=null;cancelAnimationFrame(marqueeFrame);marqueeFrame=null;drag.box?.remove();
  // Clear before rendering: a native Range can expand as its DOM nodes are reconciled.
  document.getSelection()?.removeAllRanges();
  if(drag.pane.hasPointerCapture(drag.id))drag.pane.releasePointerCapture(drag.id);
  if(drag.active) {
    // The committed Rust paint already includes updates received during the drag.
    deferredDragFrame=null;
    suppressCardClickUntil=performance.now()+400;
    if(commit) {
      commitMarquee(drag.ids);
      if(drag.ids.size===0) ui.dispatch('batch-toggle','');
    }
    else {
      commitMarquee(drag.original);
      if(!drag.wasSelecting) ui.dispatch('batch-toggle','');
    }
  }
  if(deferredDragFrame){const html=deferredDragFrame;deferredDragFrame=null;window.GalGearBridge.render(html);}
}
document.addEventListener('pointerdown', event => {
  if (pointerDrag || marqueeDrag || event.isPrimary === false) return;
  if (isCardScrollbar(event) || (event.pointerType === 'touch' && event.target.closest('.card-tags'))) return;
  const source = event.target.closest('[data-game-id]');
  const grid=event.target.closest('.game-grid,.folder-grid');
  if(wasmReady && event.button===0 && !event.altKey && grid && !document.querySelector('.library-bar [data-action=batch-toggle]:disabled') && !event.target.closest('.card-action,.card-remove') && !document.querySelector('.library-overlay,.detail-overlay,.game-context-menu')) {
    const pane=document.getElementById('page-scroll');
    if(!pane) return;
    const bounds=grid.getBoundingClientRect();
    const scope=grid.closest('.library-page');
    if(!scope) return;
    document.getSelection()?.removeAllRanges();
    const original=[...scope.querySelectorAll(selectionCards)].filter(card=>card.classList.contains('is-selected')).map(selectionKey);
    marqueeDrag={id:event.pointerId,pane,grid,scope,offsetX:event.clientX-bounds.left,offsetY:event.clientY-bounds.top,startX:event.clientX,startY:event.clientY+pane.scrollTop,x:event.clientX,y:event.clientY,active:false,wasSelecting:!!document.querySelector('.library-bar.selecting'),original,initial:event.ctrlKey||event.shiftKey?original:[],ids:new Set()};
    return;
  }
  if (!wasmReady || event.button !== 0 || !source || event.target.closest('.card-action,.card-remove') || document.querySelector('.library-overlay,.detail-overlay')) return;
  pointerDrag = { source, id: event.pointerId, x: event.clientX, y: event.clientY };
  document.getSelection()?.removeAllRanges();
});
// Block native selection from pointerdown, including movement below the drag threshold.
// Cancelling selectstart keeps ordinary card focus/click behavior intact.
document.addEventListener('selectstart', event => {
  if (marqueeDrag || pointerDrag) event.preventDefault();
}, true);
document.addEventListener('pointermove', event => {
  if(marqueeDrag && marqueeDrag.id===event.pointerId) {
    const drag=marqueeDrag;drag.x=event.clientX;drag.y=event.clientY;
    if(!drag.active && Math.hypot(drag.x-drag.startX,drag.y+drag.pane.scrollTop-drag.startY)>=6) {
      if(!drag.wasSelecting) {
        // Render batch controls before capturing the pointer and painting the rectangle.
        marqueeDrag=null;
        ui.dispatch('batch-toggle','');
        marqueeDrag=drag;
        if(!document.querySelector('.library-bar.selecting')) { finishMarquee(false); return; }
        drag.pane=document.getElementById('page-scroll');
        const bounds=drag.grid.getBoundingClientRect();
        drag.startX=bounds.left+drag.offsetX;
        drag.startY=bounds.top+drag.offsetY+drag.pane.scrollTop;
      }
      drag.active=true;drag.pane.setPointerCapture(event.pointerId);
      drag.box=document.createElement('div');drag.box.className='marquee-box';drag.box.setAttribute('aria-hidden','true');document.body.append(drag.box);paintMarquee();
    }
    if(drag.active)event.preventDefault();return;
  }
  if (!pointerDrag || pointerDrag.id !== event.pointerId) return;
  if (!dragPayload) {
    if (Math.hypot(event.clientX - pointerDrag.x, event.clientY - pointerDrag.y) < 8) return;
    dragPayload = ui.library_drag_ids(pointerDrag.source.dataset.gameId);
    if (!dragPayload) { finishPointerDrag(); return; }
    pointerDrag.source.setPointerCapture(event.pointerId);
    dragPreview = pointerDrag.source.cloneNode(true);
    dragPreview.removeAttribute('id'); dragPreview.querySelectorAll('[id]').forEach(e => e.removeAttribute('id'));
    dragPreview.classList.add('drag-preview'); dragPreview.setAttribute('aria-hidden', 'true'); dragPreview.inert = true;
    document.body.append(dragPreview);
  }
  event.preventDefault();
  dragPreview.style.left = `${event.clientX + 14}px`;
  dragPreview.style.top = `${event.clientY + 14}px`;
  const under = document.elementFromPoint(event.clientX, event.clientY);
  markDropTarget(under?.closest('[data-drop-folder],[data-drop-expand]'));
  const tree = under?.closest('.collection-tree');
  if (tree) {
    const box = tree.getBoundingClientRect();
    if (event.clientY < box.top + 24) tree.scrollTop -= 18;
    else if (event.clientY > box.bottom - 24) tree.scrollTop += 18;
  }
});
document.addEventListener('pointerup', event => {
  if(marqueeDrag && marqueeDrag.id===event.pointerId){finishMarquee(true);return;}
  if (!pointerDrag || pointerDrag.id !== event.pointerId) return;
  if (dragPayload) {
    const target = document.elementFromPoint(event.clientX, event.clientY)?.closest('[data-drop-folder]');
    if (target) ui.library_drop(target.dataset.dropFolder, dragPayload);
    suppressCardClickUntil = performance.now() + 400;
    event.preventDefault();
  }
  finishPointerDrag();
});
document.addEventListener('pointercancel', event=>{
  if(pointerDrag?.id===event.pointerId) finishPointerDrag();
  if(marqueeDrag?.id===event.pointerId) finishMarquee(false);
});
window.addEventListener('blur', () => {
  if (pointerDrag) finishPointerDrag();
  if (marqueeDrag) finishMarquee(false);
});

document.addEventListener('dragstart', event => {
  const card = event.target?.closest?.('[data-game-id]');
  if (!wasmReady || !card || !event.dataTransfer) return;
  if (pointerDrag || marqueeDrag) { event.preventDefault(); return; }
  dragPayload = ui.library_drag_ids(card.dataset.gameId);
  event.dataTransfer.setData('application/x-galgear-games', dragPayload);
  event.dataTransfer.setData('text/plain', dragPayload);
  event.dataTransfer.effectAllowed = 'copy';
});
document.addEventListener('dragover', event => {
  if (!dragPayload || !event.dataTransfer) return;
  const target = event.target?.closest?.('[data-drop-folder],[data-drop-expand]');
  if (!target) return;
  event.preventDefault(); event.dataTransfer.dropEffect = 'copy';
  document.querySelectorAll('.drop-target').forEach(e => e.classList.remove('drop-target'));
  target.classList.add('drop-target');
  const key = target.dataset.dropFolder || 'root';
  if (key !== dragHoverKey) {
    clearTimeout(dragHoverTimer); dragHoverKey = key;
    dragHoverTimer = setTimeout(() => ui.dispatch('folder-hover', target.dataset.dropFolder || ''), 550);
  }
});
document.addEventListener('drop', event => {
  const target = event.target?.closest?.('[data-drop-folder]');
  if (wasmReady && target && dragPayload) {
    // WebView2 can expose a protected/empty custom MIME payload during native drops.
    // The active internal gesture already owns the serialized Rust selection.
    event.preventDefault(); ui.library_drop(target.dataset.dropFolder, dragPayload);
  }
  clearTimeout(dragHoverTimer); dragHoverKey = null; dragPayload = '';
  document.querySelectorAll('.drop-target').forEach(e => e.classList.remove('drop-target'));
  if (deferredDragFrame) { const frame = deferredDragFrame; deferredDragFrame = null; window.GalGearBridge.render(frame); }
});
document.addEventListener('dragend', () => {
  clearTimeout(dragHoverTimer); dragHoverKey = null; dragPayload = '';
  document.querySelectorAll('.drop-target').forEach(e => e.classList.remove('drop-target'));
  if (deferredDragFrame) { const frame = deferredDragFrame; deferredDragFrame = null; window.GalGearBridge.render(frame); }
});
document.addEventListener('scroll', event => {
  if (event.target.matches?.('.card-tags') && (marqueeDrag || pointerDrag)) {
    finishMarquee(false);
    finishPointerDrag();
    suppressCardClickUntil = performance.now() + 400;
  }
  if (wasmReady && !restoringScroll && event.target.isConnected && document.querySelector('.choice-popup') && event.target.matches?.('.page-scroll,.detail-scroll,.setup-table-scroll')) ui.dispatch('choice-close', '');
}, true);

const detailTagReorder = installDetailTagReorder({
  render: html => window.GalGearBridge.render(html),
  commit: movement => new Promise(resolve => {
    const completion = {resolve, started: false};
    pendingTagReorder = completion;
    ui.dispatch('detail-tag-reorder', JSON.stringify(movement));
    if (!completion.started) { pendingTagReorder = null; resolve(); }
  })
});

installLibrarySize({
  step: direction => { if (wasmReady) ui.dispatch('library-size-step', direction); },
  isDragging: () => !!(pointerDrag || marqueeDrag || dragPayload || pendingReorder || suppressCardClickUntil === Infinity)
});
installLibraryReorder({
  idsFor: id => ui.library_drag_ids(id),
  start: payload => { pointerDrag = null; finishMarquee(false); dragPayload = payload; suppressCardClickUntil = Infinity; document.getSelection()?.removeAllRanges(); },
  finish: () => { dragPayload = ''; suppressCardClickUntil = performance.now() + 400; if (deferredDragFrame) { const html = deferredDragFrame; deferredDragFrame = null; window.GalGearBridge.render(html); } },
  // Landing keeps DOM rendering deferred until persistence has either succeeded or failed.
  commit: (ids, before) => new Promise(resolve => {
    const completion = { resolve, started: false };
    pendingReorder = completion;
    ui.dispatch('library-reorder', JSON.stringify({ ids, before }));
    if (!completion.started) { pendingReorder = null; resolve(); }
  })
});

try {
  await init(); wasmReady = true;
  ui.system_theme_changed(systemTheme.matches);
  window.GalGearDiagnostics?.ready();
  if (window.__TAURI__?.event) {
    await window.__TAURI__.event.listen('library-devices-changed', () => ui.library_devices_changed());
    await window.__TAURI__.event.listen('ai-summary-progress', event => ui.ai_summary_progress(JSON.stringify(event.payload)));
    await window.__TAURI__.event.listen('setup-save-progress', event => ui.setup_save_progress(JSON.stringify(event.payload)));
    await window.__TAURI__.event.listen('scan-progress', event => ui.scan_progress(JSON.stringify(event.payload)));
    await window.__TAURI__.event.listen('game-enriched', event => ui.game_enriched(JSON.stringify(event.payload)));
    await window.__TAURI__.event.listen('cover-enhanced', async event => {
      // Keep visible artwork decoded before replacing it. Other games' 4K backgrounds
      // are decoded by home-backdrop only when selected, avoiding unused image buffers.
      const data = event.payload;
      try {
        const sources = [nativeAssetUrls(data.cover)];
        if (document.querySelector('.home-game.selected')?.dataset.value === data.id) {
          sources.push(nativeAssetUrls(`http://galgear-cover.localhost/${data.cover_artwork.background}`));
        }
        await Promise.all(sources.map(src => {
          const image = new Image(); image.src = src; return image.decode();
        }));
        ui.cover_enhanced(JSON.stringify(data));
      } catch (error) { window.GalGearDiagnostics?.error(error); console.warn('Artwork preload failed; keeping current cover', error); }
    });
    await window.__TAURI__.event.listen('enrichment-progress', event => ui.enrichment_progress(JSON.stringify(event.payload)));
    await window.__TAURI__.event.listen('title-refresh-started', event => ui.title_refresh_started(event.payload));
    await window.__TAURI__.event.listen('fan-download-progress', event => ui.download_progress(JSON.stringify(event.payload)));
    await window.__TAURI__.event.listen('fan-status-updated', event => ui.fan_status_updated(JSON.stringify(event.payload)));
    await window.__TAURI__.event.listen('runtime-updated', event => ui.runtime_updated(JSON.stringify(event.payload)));
    await window.__TAURI__.event.listen('magpie-hotkey-updated', event => ui.magpie_hotkey_updated(JSON.stringify(event.payload)));
    await window.__TAURI__.event.listen('playtime-updated', event => ui.playtime_updated(JSON.stringify(event.payload)));
    await window.__TAURI__.event.listen('backup-completed', event => ui.backup_completed(JSON.stringify(event.payload)));
    await window.__TAURI__.event.listen('tool-failed', event => ui.tool_failed(JSON.stringify(event.payload)));
    await window.__TAURI__.event.listen('screenshot-updated', event => ui.screenshot_updated(event.payload));
    await window.__TAURI__.event.listen('screenshot-completed', event => ui.screenshot_completed(JSON.stringify(event.payload)));
  }
}
catch (error) {
  window.GalGearDiagnostics?.error(error);
  const screen = document.createElement('div');
  screen.className = 'boot-screen';
  screen.textContent = String(error);
  document.getElementById('app').replaceChildren(screen);
}

installHomeNavigation(ui.dispatch, () => wasmReady);
installCoverResolutions();
startGamepad();
