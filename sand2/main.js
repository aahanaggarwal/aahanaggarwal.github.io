import {loadGame} from './bridge.js';

let epoch = 0;
let dispose;

export function cleanup() { epoch++; dispose?.(); dispose = undefined; }

export async function run() {
  cleanup();
  const generation = epoch;
  const root = document.getElementById('s2');
  if (!root) return;
  const el = name => root.querySelector(`#s2-${name}`);
  const requestedWidth = Number(el('size').value);
  const WIDTH = [36, 48, 72, 96].includes(requestedWidth) ? requestedWidth : 48;
  const HEIGHT = WIDTH * 2 / 3;
  el('materials').replaceChildren();
  el('categories').replaceChildren();
  el('hover').hidden = true;
  el('loading').hidden = false;
  el('loading').textContent = 'LOADING SIMULATION...';
  el('speed').textContent = 'Fast';
  el('speed').setAttribute('aria-label', 'Simulation playback: fast speed');
  el('undo').disabled = true;
  root.dataset.state = 'loading';
  document.body.classList.add('s2-active');
  const controller = new AbortController();
  const signal = controller.signal;
  let api, animation, pointer = null, drawing = false, eraseStroke = false, lastPaint;
  let paused = false, speed = 1, brush = Number(el('brush').value), material, count = 0, view = Number(el('view').value);
  let MATERIALS = [];
  let MATERIAL_COLORS = new Map();
  let activeCategory = 'common';
  let previewItem = null;
  let lastInspectText = '';
  let activePointer = null;
  let lastTime = 0, accumulator = 0, frames = 0, statsTime = 0;
  let history = 0, seenFailures = 0n, accuracyLimit = false;
  const decoder = new TextDecoder();
  const textResult = (pointer, length) => decoder.decode(new Uint8Array(api.memory.buffer, pointer, length));
  const canvas = el('canvas');
  const ctx = canvas.getContext('2d', {alpha: false});
  const buffer = document.createElement('canvas');
  buffer.width = WIDTH; buffer.height = HEIGHT;
  const bufferCtx = buffer.getContext('2d', {alpha: false});
  const on = (target, event, action, options = {}) => target.addEventListener(event, action, {...options, signal});
  let image, cachedBuffer = null, cachedPixels = -1, renderedVersion = -1;
  const draw = () => {
    count = api.world_render(view);
    const pixelsPtr = api.world_pixels();
    const version = api.frame_version ? api.frame_version() : -1;
    // The module can grow its memory; never retain a detached typed-array view.
    if (!image || api.memory.buffer !== cachedBuffer || pixelsPtr !== cachedPixels) {
      cachedBuffer = api.memory.buffer;
      cachedPixels = pixelsPtr;
      image = new ImageData(new Uint8ClampedArray(cachedBuffer, pixelsPtr, WIDTH * HEIGHT * 4), WIDTH, HEIGHT);
      renderedVersion = -1;
    }
    if (version < 0 || version !== renderedVersion) {
      bufferCtx.putImageData(image, 0, 0);
      renderedVersion = version;
    }
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(buffer, 0, 0, canvas.width, canvas.height);
    if (pointer) {
      ctx.strokeStyle = material.id === 0 || eraseStroke ? '#f5ada6cc' : '#dde8ddaa';
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.arc(pointer.x * canvas.width / WIDTH, pointer.y * canvas.height / HEIGHT, (brush + .5) * canvas.width / WIDTH, 0, Math.PI * 2);
      ctx.stroke();
    }
    el('empty-hint').hidden = count !== 0 || el('scene').value !== '0';
    updateHover();
  };
  const updateHover = () => {
    if (!api || accuracyLimit) { el('hover').hidden = true; return; }
    if (!pointer) { el('hover').hidden = true; return; }
    const cx = Math.min(WIDTH - 1, Math.max(0, Math.floor(pointer.x)));
    const cy = Math.min(HEIGHT - 1, Math.max(0, Math.floor(pointer.y)));
    const p = api.world_inspect(cx, cy);
    const info = textResult(p, api.world_text_length());
    if (!info) return;
    if (info !== lastInspectText) {
      lastInspectText = info;
      el('inspect').textContent = info;
      const name = info.split(' | ')[0];
      el('hover-swatch').style.background = MATERIAL_COLORS.get(name) ?? '#0a0a0a';
      el('hover-text').textContent = info;
    }
    el('hover').hidden = false;
  };
  const snapshot = () => {
    if (!api) return;
    history = api.world_checkpoint();
    el('undo').disabled = false;
  };
  const stopDrawing = () => { activePointer = null; drawing = false; eraseStroke = false; lastPaint = undefined; };
  dispose = () => {
    controller.abort(); cancelAnimationFrame(animation);
    stopDrawing(); api?.world_free(); api = undefined;
    document.body.classList.remove('s2-active');
  };
  const showMaterialInfo = item => {
    el('selected-name').textContent = item.name;
    el('selected-type').textContent = item.type;
    el('selected-description').textContent = item.description;
    el('selected-swatch').style.background = item.color;
  };
  const select = item => {
    material = item;
    root.querySelectorAll('[data-material]').forEach(button => button.setAttribute('aria-pressed', String(Number(button.dataset.material) === item.id)));
    if (!previewItem) showMaterialInfo(item);
    root.style.setProperty('--selected-color', item.color);
  };
  const eraser = {id: 0, name: 'Eraser', type: 'TOOL', color: '#dfa19a', key: 'E', description: 'Make room for your next idea. Right-click or hold Shift while drawing to erase, too.'};
  const COMMON_IDS = new Set([1, 2, 11, 6, 9, 5, 3, 4, 7, 8, 15, 20, 32, 16]);
  const CATEGORIES = [
    {id: 'common', label: 'Common', match: item => COMMON_IDS.has(item.id)},
    {id: 'liquid', label: 'Liquids', match: item => item.type === 'LIQUID'},
    {id: 'solid', label: 'Solids', match: item => item.type === 'SOLID' || item.type === 'BIOMASS'},
    {id: 'powder', label: 'Powders', match: item => item.type === 'POWDER'},
    {id: 'gas', label: 'Gases', match: item => item.type === 'GAS'},
    {id: 'all', label: 'All', match: () => true},
  ];
  const makeMaterialButton = item => {
    const button = document.createElement('button');
    button.type = 'button'; button.className = 's2-material'; button.dataset.material = item.id;
    button.setAttribute('aria-pressed', String(material && item.id === material.id));
    button.setAttribute('aria-label', `${item.name}${item.key ? ` (${item.key})` : ''}`);
    button.title = `${item.name} (${item.type}) — ${item.description}`;
    const swatch = document.createElement('span');
    swatch.className = 's2-swatch'; swatch.style.background = item.color; swatch.setAttribute('aria-hidden', 'true');
    const label = document.createElement('span'); label.textContent = item.name;
    button.append(swatch, label);
    if (item.key) { const key = document.createElement('kbd'); key.textContent = item.key; button.append(key); }
    on(button, 'click', () => select(item.id === 0 && material.id === 0 ? MATERIALS[0] : item));
    on(button, 'pointerenter', () => { previewItem = item; showMaterialInfo(item); });
    on(button, 'pointerleave', () => { previewItem = null; showMaterialInfo(material); });
    on(button, 'focus', () => { previewItem = item; showMaterialInfo(item); });
    on(button, 'blur', () => { previewItem = null; showMaterialInfo(material); });
    return button;
  };
  const renderMaterials = () => {
    const category = CATEGORIES.find(c => c.id === activeCategory) ?? CATEGORIES[0];
    root.querySelectorAll('[data-category]').forEach(tab => tab.setAttribute('aria-selected', String(tab.dataset.category === category.id)));
    el('materials').replaceChildren();
    for (const item of MATERIALS.filter(category.match)) el('materials').append(makeMaterialButton(item));
    el('materials').append(makeMaterialButton(eraser));
  };
  const setPaused = value => {
    paused = value; accumulator = 0;
    if (!value) accuracyLimit = false;
    if (value) api?.world_pause();
    el('play-label').textContent = value ? 'Play' : 'Pause';
    el('play-icon').textContent = value ? '▷' : 'Ⅱ';
    el('play').setAttribute('aria-label', value ? 'Play simulation' : 'Pause simulation');
    el('paused').hidden = !value;
    el('state').textContent = value ? 'PAUSED' : 'RUNNING';
    root.dataset.paused = String(value);
  };
  const setBrush = value => {
    brush = Math.min(16, Math.max(1, value));
    el('brush').value = brush; el('brush-value').value = brush;
  };
  const setScene = (name, remember = true) => {
    if (remember) snapshot();
    stopDrawing(); accuracyLimit = false; api.world_scene(Number(name));
    el('scene').value = name;
    accumulator = 0;
    draw();
    el('count').textContent = count.toLocaleString();
  };
  const undo = () => {
    if (!history) return;
    stopDrawing(); accuracyLimit = false; history = api.world_undo();
    el('undo').disabled = history === 0;
    draw();
  };
  const paint = () => {
    if (!pointer || !drawing) return;
    const previous = lastPaint ?? pointer;
    const distance = Math.hypot(pointer.x - previous.x, pointer.y - previous.y);
    const steps = Math.max(1, Math.ceil(distance / Math.max(1, brush * .5)));
    for (let i = 1; i <= steps; i++) {
      api.world_paint(Math.round(previous.x + (pointer.x - previous.x) * i / steps), Math.round(previous.y + (pointer.y - previous.y) * i / steps), brush, eraseStroke ? 0 : material.id);
    }
    lastPaint = {...pointer};
  };
  const location = event => {
    const bounds = canvas.getBoundingClientRect();
    return {x: (event.clientX - bounds.left) / bounds.width * WIDTH, y: (event.clientY - bounds.top) / bounds.height * HEIGHT};
  };
  on(el('size'), 'change', () => { void run(); });
  try {
    api = await loadGame(WIDTH, HEIGHT, error => {
      if (generation !== epoch || !root.isConnected) return;
      console.error('Sand 2 worker:', error);
      root.dataset.state = 'error';
      el('loading').hidden = false;
      el('loading').textContent = 'Simulation stopped. Reload to start again.';
      setPaused(true);
    });
    if (generation !== epoch || !root.isConnected) { api.world_free(); return; }
    api.world_new(WIDTH, HEIGHT);
    const cataloguePointer = api.world_catalogue();
    MATERIALS = JSON.parse(textResult(cataloguePointer, api.world_text_length())).map((item, index) => ({...item, color: `#${item.color.toString(16).padStart(6, '0')}`, key: index < 9 ? String(index + 1) : ''}));
    MATERIAL_COLORS = new Map([['Air', '#0a0a0a'], ...MATERIALS.map(item => [item.name, item.color])]);
    material = MATERIALS[0];
    for (const category of CATEGORIES) {
      const tab = document.createElement('button');
      tab.type = 'button'; tab.className = 's2-category'; tab.setAttribute('role', 'tab'); tab.dataset.category = category.id;
      tab.textContent = category.label;
      tab.setAttribute('aria-selected', String(category.id === activeCategory));
      on(tab, 'click', () => { activeCategory = category.id; renderMaterials(); });
      el('categories').append(tab);
    }
    renderMaterials();
    select(material);
    el('loading').hidden = true;
    root.dataset.state = 'ready';
    setPaused(false);
    setScene(el('scene').value, false);

    on(el('play'), 'click', () => setPaused(!paused));
    on(el('step'), 'click', () => { setPaused(true); api.world_step(); draw(); });
    on(el('speed'), 'click', () => {
      speed = speed === 1 ? .5 : speed === .5 ? .25 : 1;
      el('speed').textContent = speed === 1 ? 'Fast' : speed === .5 ? 'Medium' : 'Slow';
      el('speed').setAttribute('aria-label', `Simulation playback: ${speed === 1 ? 'fast' : speed === .5 ? 'medium' : 'slow'} speed`);
    });
    on(el('brush'), 'input', event => setBrush(Number(event.target.value)));
    on(el('undo'), 'click', undo);
    on(el('clear'), 'click', () => setScene('0'));
    on(el('scene'), 'change', event => setScene(event.target.value));
    on(el('view'), 'change', event => { view = Number(event.target.value); draw(); });
    on(el('snapshot'), 'click', () => {
      const picture = document.createElement('canvas');
      picture.width = WIDTH * 4; picture.height = HEIGHT * 4;
      const pictureCtx = picture.getContext('2d'); pictureCtx.imageSmoothingEnabled = false;
      pictureCtx.drawImage(buffer, 0, 0, picture.width, picture.height);
      picture.toBlob(blob => {
        if (!blob) return;
        const link = document.createElement('a'); link.href = URL.createObjectURL(blob);
        link.download = 'sand-game-2.png'; link.click();
        setTimeout(() => URL.revokeObjectURL(link.href), 1000);
      });
    });
    on(canvas, 'pointerdown', event => {
      if (drawing || (event.button !== 0 && event.button !== 2)) return;
      event.preventDefault(); canvas.focus({preventScroll: true});
      canvas.setPointerCapture(event.pointerId);
      snapshot(); activePointer = event.pointerId; pointer = location(event); drawing = true;
      eraseStroke = event.button === 2 || event.shiftKey;
      lastPaint = undefined; paint();
    });
    on(canvas, 'pointermove', event => { if (drawing && event.pointerId !== activePointer) return; pointer = location(event); if (drawing) paint(); updateHover(); });
    on(canvas, 'pointerup', event => { if (event.pointerId !== activePointer) return; if (canvas.hasPointerCapture(event.pointerId)) canvas.releasePointerCapture(event.pointerId); stopDrawing(); });
    on(canvas, 'pointercancel', event => { if (event.pointerId === activePointer) stopDrawing(); });
    on(canvas, 'lostpointercapture', event => { if (event.pointerId === activePointer) stopDrawing(); });
    on(canvas, 'pointerleave', () => { if (!drawing) { pointer = null; el('hover').hidden = true; } });
    on(canvas, 'contextmenu', event => event.preventDefault());
    on(window, 'blur', () => { stopDrawing(); pointer = null; el('hover').hidden = true; });
    on(document, 'visibilitychange', () => { stopDrawing(); lastTime = 0; accumulator = 0; });
    on(document, 'keydown', event => {
      if (/^(INPUT|SELECT|TEXTAREA)$/.test(event.target.tagName) || event.target.isContentEditable || event.metaKey || event.altKey) return;
      const key = event.key.toLowerCase();
      if (event.code === 'Space') { if (event.target.tagName === 'BUTTON' || event.target.tagName === 'A') return; event.preventDefault(); setPaused(!paused); }
      else if (key === 'z') { event.preventDefault(); undo(); }
      else if (event.ctrlKey) return;
      else if (key === 'e') select(eraser);
      else if (key === 'h') { view = view === 1 ? 0 : 1; el('view').value = String(view); }
      else if (key === '[' || key === '-') setBrush(brush - 1);
      else if (key === ']' || key === '=') setBrush(brush + 1);
      else if (key === '.') { setPaused(true); api.world_step(); draw(); }
      else { const item = MATERIALS.find(item => item.key && item.key === key); if (item) select(item); }
    });
    const loop = time => {
      if (generation !== epoch || !root.isConnected) return;
      if (document.hidden) { lastTime = 0; animation = requestAnimationFrame(loop); return; }
      if (!lastTime) lastTime = time;
      const elapsed = Math.min(80, time - lastTime); lastTime = time;
      if (drawing) paint();
      if (!paused) {
        const interval = api.simulation_interval() / speed;
        accumulator = Math.min(accumulator + elapsed, interval * 2);
        if (accumulator >= interval) { api.world_tick(); accumulator -= interval; }
      }
      draw(); frames++;
      if (time - statsTime > 500) {
        const failures = api.world_solver_failures();
        if (failures > seenFailures) { setPaused(true); accuracyLimit = true; }
        seenFailures = failures;
        if (failures === 0n) accuracyLimit = false;
        if (accuracyLimit) {
          el('state').textContent = 'ACCURACY LIMIT';
          el('inspect').textContent = 'Physics paused because this scene exceeded the model’s accuracy limit. Undo, edit or clear the scene, then press Play to try again.';
          el('hover').hidden = true;
        }
        el('time').textContent = `${(Number(api.world_time_ms()) / 1000).toFixed(3)} s`;
        el('count').textContent = count.toLocaleString();
        el('fps').textContent = `${Math.min(240, Math.round(frames * 1000 / (time - statsTime)))} FPS · ${api.simulation_hz()} Hz`;
        frames = 0; statsTime = time;
      }
      animation = requestAnimationFrame(loop);
    };
    animation = requestAnimationFrame(loop);
  } catch (error) {
    if (generation !== epoch || !root.isConnected) return;
    console.error('Sand Game 2 failed:', error);
    root.dataset.state = 'error';
    el('loading').textContent = 'This world could not load. Reload the page to try again.';
    el('state').textContent = 'WORLD UNAVAILABLE';
  }
}
