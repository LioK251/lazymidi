/* Shared canvas artwork for the player and its settings previews. */
(function () {
  'use strict';

  // Avoid millions of global lookups in the Lumen and Supernova texture loops.
  const { Math } = globalThis;

  const classic = {
    name: 'Classic', description: 'Polished keys & colorful light',
    background: ['#131a2e', '#0a0e17', '#05070d'], accent: '#a855f7',
    colors: [[168,85,247], [59,130,246], [16,185,129], [245,158,11], [239,68,68], [236,72,153], [34,211,238], [132,204,22]],
    white: ['#ffffff', '#e8e8ea', '#cfcfd4'], black: ['#3a3a3e', '#1a1a1a', '#0c0c0e'],
    grid: 'rgba(130,150,190,0.13)', border: '#b0b0b0', label: '#666674', particles: true,
  };
  const styles = {
    classic,
    sketch: {
      name: 'Sketchbook', description: 'Animated pen lines on paper',
      background: ['#f9f7ed', '#f3f0e4', '#e9e5d6'], accent: '#424858',
      colors: [[51,81,117], [145,77,83], [61,112,91], [158,117,50], [113,85,136], [61,126,135], [136,82,61], [88,103,57]],
      white: ['#ffffff', '#f6f4e9', '#e8e5d8'], black: ['#5a6071', '#3b4050', '#252b36'],
      grid: 'rgba(70,76,90,0.13)', border: '#b9b6a9', label: '#666a75', paper: true,
    },
    symphony: {
      name: 'Symphony', description: 'Gilded ribbons & a living score',
      background: ['#ece1d2', '#fffaf0', '#f5e8d7'], accent: '#c39148',
      colors: [[176,104,36], [162,56,74], [44,116,98], [106,70,152], [46,98,156], [182,88,58], [76,122,56], [142,66,118]],
      white: ['#c6b7a3', '#fffcf4', '#e6dccc'], black: ['#211c1a', '#39302b', '#140f0e'],
      grid: 'rgba(118,81,40,0.065)', border: '#ad9982', label: '#695642', paper: true, reactive: true,
    },
    resonance: {
      ...classic, name: 'Resonance', description: 'Classic keys & ribbons of light',
      background: ['#040406', '#0b090f', '#160e14'], grid: 'rgba(205,200,194,0.065)', accent: '#ebdfd2',
      reactive: true, particles: false,
    },
    supernova: {
      name: 'Supernova', description: 'Solar eclipse & comet trails',
      background: ['#050711', '#0b1323', '#06080f'], accent: '#ffae67',
      colors: [[81,201,255], [255,147,79], [255,105,156], [255,211,112], [86,235,193], [169,139,255], [106,158,255], [236,151,255]],
      white: ['#111929', '#3e495b', '#212938'], black: ['#04060b', '#151b26', '#030409'],
      grid: 'rgba(159,190,230,0.045)', border: '#090d16', label: '#d4dfed', reactive: true,
    },
    lumen: {
      name: 'Lumen', description: 'Liquid light & pearl keys',
      background: ['#030409', '#080915', '#171927'], accent: '#e5e8ff', colors: classic.colors,
      white: ['#777c8b', '#b7bdcc', '#e4e6eb'], black: ['#242735', '#0c0d14', '#05050a'],
      grid: 'transparent', border: '#353846', label: '#515562', reactive: true,
    },
  };
  const normalize = value => Object.prototype.hasOwnProperty.call(styles, value) ? value : value ? 'resonance' : 'lumen';
  const normalizeBackground = value => typeof value === 'string' &&
    (Object.prototype.hasOwnProperty.call(styles, value) || ['solid', 'spotlight', 'image', 'video'].includes(value)) ? value : 'theme';
  const keyboardStyles = {
    theme: 'Match theme',
    classic: 'Classic',
    ivory: 'Ivory',
    sketch: 'Drawn (Sketchbook)',
    symphony: 'Symphony (Ivory & Ebony)',
    supernova: 'Supernova (Eclipse)',
    neon: 'Neon',
    lumen: 'Lumen (Pearl)',
  };
  const normalizeKeyboard = value => Object.prototype.hasOwnProperty.call(keyboardStyles, value) ? value : 'theme';
  const effectiveKeyboard = (value,theme) => normalizeKeyboard(value)==='theme' && theme==='sketch' ? 'sketch' : normalizeKeyboard(value);
  const noteStyles = {
    theme: 'Match theme',
    classic: 'Classic (Glossy)',
    sketch: 'Drawn (Sketchbook)',
    symphony: 'Symphony (Ribbons)',
    resonance: 'Resonance (Glass)',
    supernova: 'Supernova (Comets)',
    lumen: 'Lumen (Glass)',
  };
  const normalizeNoteStyle = value => Object.prototype.hasOwnProperty.call(noteStyles, value) ? value : 'theme';
  const effectiveNoteStyle = (value, theme) => {
    const normalized = normalizeNoteStyle(value);
    return normalized === 'theme' ? normalize(theme) : normalized;
  };
  const sheetStyles = {
    theme: 'Match theme',
    classic: 'Classic (Engraved)',
    sketch: 'Drawn (Sketchbook)',
  };
  const normalizeSheetStyle = value => Object.prototype.hasOwnProperty.call(sheetStyles, value) ? value : 'theme';
  const effectiveSheetStyle = (value, theme) => {
    const normalized = normalizeSheetStyle(value);
    return normalized === 'theme' ? (normalize(theme) === 'sketch' ? 'sketch' : 'classic') : normalized;
  };
  const keyColor = (color,isBlack) => isBlack ? color.map(v=>Math.round(v*0.8)) : color;
  function keyboard(styleId, theme) {
    if (styleId === 'ivory') return {
      white: ['#ffffff', '#faf9f5', '#e8e6e0'], black: ['#3d424d', '#252b36', '#141a24'],
      border: '#b6b7b5', label: '#666b75', felt: '#252b36', activeLabel: '#202633',
    };
    if (styleId === 'sketch') return {
      white: ['#f5f2e9', '#f5f2e9', '#f5f2e9'], black: ['#454542', '#454542', '#454542'],
      border: '#67665f', label: '#66635c', felt: '#929087', activeLabel: '#35342e',
    };
    if (styleId === 'neon') return {
      white: ['#3c205a', '#25183f', '#12162e'], black: ['#181a3c', '#0e1230', '#050b20'],
      border: '#42e4ef', label: '#a7ecf2', felt: '#46ecf1', activeLabel: '#ffffff',
    };
    const source = Object.prototype.hasOwnProperty.call(styles, styleId) ? styles[styleId] : theme;
    return { white: source.white, black: source.black, border: source.border,
      label: source.label, felt: source.accent, activeLabel: source.paper ? '#342d28' : '#ffffff' };
  }

  function sketchShape(ctx,x,y,width,height,phase){
    const wobble=Math.sin(phase)*Math.min(1.1,width*0.12);
    ctx.beginPath();ctx.moveTo(x+1,y+1);ctx.lineTo(x+width-1,y);
    ctx.lineTo(x+width+wobble,y+height*0.35);ctx.lineTo(x+width-0.5,y+height-1);
    ctx.lineTo(x+1,y+height);ctx.lineTo(x-wobble,y+height*0.65);ctx.closePath();
  }
  function sketchHatch(ctx,x,y,width,height,phase,moving){
    ctx.beginPath();
    const spacing=Math.max(7,(width+height*2)/120);
    for(let offset=-height;offset<width+1.4;offset+=spacing){
      const drift=Math.sin(offset*0.19+phase)*(moving?1.4:0.5);
      ctx.moveTo(x+offset+drift,y+height);ctx.lineTo(x+offset+height+drift,y);
    }
    ctx.stroke();
  }
  function keyboardDetail(ctx, styleId, x, y, width, height, isBlack, motion = null, seed = 0) {
    if (styleId === 'symphony' || styleId === 'supernova') {
      const solar = styleId === 'supernova';
      const lip = Math.min(isBlack ? 6 : 4, height * 0.12);
      const edge = y + height - lip;
      ctx.fillStyle = isBlack ? 'rgba(0,0,0,0.6)' : 'rgba(0,0,0,0.14)';
      ctx.fillRect(x + 0.5, edge, width - 1, lip);
      ctx.fillStyle = solar ? 'rgba(194,222,255,0.32)' : 'rgba(255,244,216,0.60)';
      ctx.fillRect(x + 1, y + 2, 0.85, height - lip - 2);
      ctx.fillRect(x + 1, edge - 1, width - 2, 1);
      if (isBlack) {
        ctx.fillStyle = 'rgba(255,255,255,0.08)';
        ctx.beginPath();
        ctx.moveTo(x + 1.5, y + 2); ctx.lineTo(x + width - 1, y + 2);
        ctx.lineTo(x + width - 1, edge - height * 0.13); ctx.lineTo(x + 1.5, edge);
        ctx.fill();
      }
    } else if (styleId === 'sketch') {
      ctx.save();
      const phase=seed*7.13+(motion?Math.floor(motion.time*8):0)*1.73;
      const sway=motion?(motion.held?0.7:0.25):0;
      ctx.translate(Math.sin(phase)*sway,Math.cos(phase*0.7)*sway*0.5);
      ctx.strokeStyle=isBlack?'rgba(230,228,217,0.75)':'rgba(78,76,67,0.75)';
      ctx.lineWidth=1.2;sketchShape(ctx,x,y,width,height,phase);ctx.stroke();ctx.clip();
      ctx.strokeStyle=isBlack?'rgba(230,228,217,0.2)':'rgba(90,87,75,0.18)';
      ctx.lineWidth=0.8;sketchHatch(ctx,x,y,width,height,phase,!!motion);
      ctx.restore();
    } else if (styleId === 'neon') {
      ctx.save();
      ctx.strokeStyle = isBlack ? '#b875ff' : '#4de7f2';
      ctx.globalAlpha = isBlack ? 0.72 : 0.52;
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(x + 1, y + height - 1);
      ctx.lineTo(x + width - 1, y + height - 1);
      ctx.stroke();
      ctx.restore();
    } else if (styleId === 'ivory' && !isBlack) {
      ctx.fillStyle = 'rgba(255,255,255,0.6)';
      ctx.fillRect(x + 1, y + 5, Math.max(1, width - 2), 1);
    }
  }

  function keyboardPreview(canvas, styleId, themeId) {
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    styleId=effectiveKeyboard(styleId,normalize(themeId));
    const palette = keyboard(styleId, styles[normalize(themeId)]);
    canvas.width = 640; canvas.height = 100;
    const whiteWidth = 32;
    if (styleId === 'lumen' || (styleId === 'theme' && themeId === 'lumen')) {
      lumenKeyboardPreview(ctx, 640, 5, 95, 20, {});
      return;
    }
    ctx.fillStyle = palette.felt; ctx.fillRect(0, 0, 640, 5);
    for (let i = 0; i < 20; i++) {
      const x = i * whiteWidth;
      const grad = ctx.createLinearGradient(0, 5, 0, 100);
      grad.addColorStop(0, palette.white[0]); grad.addColorStop(0.85, palette.white[1]); grad.addColorStop(1, palette.white[2]);
      ctx.fillStyle = grad; ctx.fillRect(x, 5, whiteWidth, 95);
      ctx.strokeStyle = palette.border; ctx.strokeRect(x, 5, whiteWidth, 95);
      keyboardDetail(ctx, styleId, x, 5, whiteWidth, 95, false);
    }
    for (let i = 0; i < 19; i++) {
      if ([2, 6].includes(i % 7)) continue;
      const x = (i + 1) * whiteWidth - (styleId === 'ivory' ? 7 : 9);
      const blackWidth = styleId === 'ivory' ? 14 : 18;
      const grad = ctx.createLinearGradient(0, 5, 0, 67);
      grad.addColorStop(0, palette.black[0]); grad.addColorStop(0.18, palette.black[1]); grad.addColorStop(1, palette.black[2]);
      ctx.fillStyle = grad; ctx.fillRect(x, 5, blackWidth, 62);
      keyboardDetail(ctx, styleId, x, 5, blackWidth, 62, true);
    }
  }

  const rgba = (color, alpha) => `rgba(${color.join(',')},${alpha})`;
  const textures = new WeakMap();

  function texture(ctx, kind) {
    let cache = textures.get(ctx);
    if (!cache) { cache = {}; textures.set(ctx, cache); }
    if (cache[kind]) return cache[kind];
    if (kind === 'caustics') return cache[kind] = ctx.createPattern(caustics(), 'repeat');
    const tile = document.createElement('canvas');
    tile.width = tile.height = 128;
    const brush = tile.getContext('2d');
    let seed = 71;
    const random = () => { seed = (seed * 1664525 + 1013904223) >>> 0; return seed / 4294967296; };
    for (let i = 0; i < (kind === 'wax' ? 2400 : 1600); i++) {
      const x = random() * 128, y = random() * 128;
      brush.fillStyle = kind === 'wax' ? `rgba(255,249,229,${0.15 + random() * 0.5})` : `rgba(99,81,61,${random() * 0.075})`;
      brush.fillRect(x, y, 0.4 + random() * 1.4, 0.4 + random());
    }
    cache[kind] = ctx.createPattern(tile, 'repeat');
    return cache[kind];
  }

  function paper(ctx, width, height) {
    ctx.fillStyle = texture(ctx, 'paper');
    ctx.fillRect(0, 0, width, height);
  }

  function glow(ctx, x, y, rx, ry, color, opacity, startY = -1, height = 2) {
    if (opacity <= 0 || rx <= 0 || ry <= 0) return;
    ctx.save();
    ctx.translate(x, y);
    ctx.scale(rx, ry);
    const g = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
    g.addColorStop(0, rgba(color, opacity));
    g.addColorStop(0.34, rgba(color, opacity * 0.48));
    g.addColorStop(1, rgba(color, 0));
    ctx.fillStyle = g;
    ctx.fillRect(-1, startY, 2, height);
    ctx.restore();
  }

  // Tile warped cell boundaries so the light can flow through a key and its note without a seam.
  let causticTile;
  function caustics() {
    if (causticTile) return causticTile;
    const tile = document.createElement('canvas');
    const size = tile.width = tile.height = 512;
    const brush = tile.getContext('2d');
    const pixels = brush.createImageData(size, size);
    const tau = 2 * Math.PI;
    const cells = 5;
    const points = Array.from({length: cells * cells}, (_, i) =>
      [0.5 + 0.37 * Math.sin(i * 23.41), 0.5 + 0.37 * Math.cos(i * 5.11)]);
    for (let i = 0; i < size * size; i++) {
      const u = i % size / size, v = Math.floor(i / size) / size;
      const x = cells * u + 0.38 * Math.sin(tau * (u + 2*v)) + 0.14 * Math.cos(tau * (4*v - u));
      const y = cells * v + 0.31 * Math.sin(tau * (2*u - v)) + 0.18 * Math.cos(tau * (v + 4*u));
      let first = Infinity, second = Infinity;
      for (let cy = Math.floor(y) - 1; cy <= Math.floor(y) + 1; cy++) {
        for (let cx = Math.floor(x) - 1; cx <= Math.floor(x) + 1; cx++) {
          const point = points[(cy + cells) % cells * cells + (cx + cells) % cells];
          const d = (x - cx - point[0]) ** 2 + (y - cy - point[1]) ** 2;
          if (d < first) { second = first; first = d; }
          else if (d < second) second = d;
        }
      }
      const gap = Math.sqrt(second) - Math.sqrt(first);
      pixels.data[i*4] = pixels.data[i*4+1] = pixels.data[i*4+2] = 255;
      const intensity = 0.74 + 0.26 * Math.sin(tau * (u + 3*v));
      pixels.data[i*4+3] = 255 * intensity * (0.53 * Math.exp(-340 * gap * gap) + 0.42 * Math.exp(-7 * gap));
    }
    brush.putImageData(pixels, 0, 0);
    return causticTile = tile;
  }

  function refraction(ctx, x, y, w, h, time, pitch, strength, rail = 0) {
    const scale = w / 52;
    const dx = (pitch * 79 + 10 * Math.sin(time * 1.17 + pitch)) % 256;
    const dy = (pitch * 61 + time * 27) % 256;
    ctx.save();
    ctx.globalAlpha *= strength;
    ctx.globalCompositeOperation = 'lighter';
    ctx.translate(x, rail);
    ctx.scale(scale, scale * 0.55);
    ctx.translate(-2*dx, -2*dy);
    ctx.fillStyle = texture(ctx, 'caustics');
    ctx.fillRect(2*dx, 2*dy + (y-rail) / (scale * 0.55), 52, h / (scale * 0.55));
    ctx.restore();
  }

  const silver = [244, 247, 255];
  // Blur once per color. Repeated canvas shadows stall dense passages on software renderers.
  function lumenBloom(col) {
    const id = 'lumen:' + col;
    if (sprites.has(id)) return sprites.get(id);
    const tile = document.createElement('canvas');
    tile.width = 240; tile.height = 360;
    const brush = tile.getContext('2d');
    brush.globalCompositeOperation = 'lighter';
    // Keep only the blur in the sprite. A stretched hard edge would double the outline on short taps.
    brush.save();
    brush.beginPath(); brush.roundRect(-160, 40, 40, 80, 9);
    brush.shadowOffsetX = 200;
    brush.strokeStyle = brush.shadowColor = rgba(col, 0.86);
    brush.lineWidth = 6;
    brush.shadowBlur = 29; brush.stroke();
    brush.shadowBlur = 9; brush.stroke();
    brush.restore();
    glow(brush, 120, 260, 114, 90, col, 0.34);
    glow(brush, 120, 260, 114, 7, col, 0.92);
    glow(brush, 120, 260, 28, 42, col, 0.88);
    if (sprites.size >= 128) sprites.delete(sprites.keys().next().value);
    sprites.set(id, tile);
    return tile;
  }

  function lumenNote(ctx, x, y, w, h, col, velocity, active, motion, paper) {
    const {time, playheadY, rising, midi} = motion;
    const power = 0.46 + 0.54 * velocity;
    const top = Math.max(-w*2, y), bottom = Math.min(y + h, playheadY + w*2);
    const length = bottom - top;
    if (length <= 0 || top >= playheadY || bottom <= 0) return;
    ctx.save();
    const travel = rising ? playheadY - bottom : top;
    if (travel > 0) {
      const extent = Math.min(1, travel/(4*w));
      // The player stops drawing the note when its trailing edge leaves the roll.
      const fade = Math.min(1, (playheadY - travel)/w);
      glow(ctx, x+w/2, rising ? bottom : top, w*0.77, 4*w, col, 0.15 * power * fade, 0, rising ? extent : -extent);
    }
    // On pale paper the glass needs a shadow underneath its luminous rim.
    const bloom = lumenBloom(paper ? [32, 26, 47] : col);
    ctx.save();
    ctx.globalCompositeOperation = paper ? 'source-over' : 'lighter';
    ctx.globalAlpha *= power * Math.min(1, 0.43 + length/w) * (paper ? 0.6 : 0.91);
    const cap = Math.min(length/2, w*0.5);
    const sourceCap = 40 + 40*cap/w;
    ctx.drawImage(bloom, 0,0,120,sourceCap, x-w,top-w,3*w,w+cap);
    if (length > w) ctx.drawImage(bloom, 0,60,120,40, x-w,top+cap,3*w,length-w);
    ctx.drawImage(bloom, 0,160-sourceCap,120,sourceCap, x-w,bottom-cap,3*w,w+cap);
    ctx.restore();

    const glass = ctx.createLinearGradient(x, 0, x+w, 0);
    glass.addColorStop(0, rgba(col, 0.93));
    glass.addColorStop(0.12, rgba(col, 0.57));
    glass.addColorStop(0.29, rgba(col, 0.28));
    glass.addColorStop(0.68, rgba(col, 0.15));
    glass.addColorStop(0.90, rgba(col, 0.51));
    glass.addColorStop(1, rgba(col, 0.95));
    ctx.beginPath();
    ctx.roundRect(x, top, w, length, Math.min(w*0.22, length*0.37));
    if (paper) {
      ctx.fillStyle = '#171526b0';
      ctx.fill();
    }
    ctx.fillStyle = glass;
    ctx.fill();
    ctx.save();
    ctx.clip();
    const sheen = ctx.createLinearGradient(x, top, x+w*0.44, top+Math.min(length,w*1.7));
    sheen.addColorStop(0, 'rgba(255,255,255,0.57)');
    sheen.addColorStop(0.22, 'rgba(255,255,255,0.10)');
    sheen.addColorStop(0.32, 'rgba(255,255,255,0.17)');
    sheen.addColorStop(0.56, 'rgba(255,255,255,0)');
    ctx.fillStyle = sheen;
    ctx.fillRect(x, top, w, length);
    refraction(ctx, x, top, w, length, time, midi, power * Math.min(0.7, length/w), playheadY);
    ctx.restore();
    const rim = ctx.createLinearGradient(x, 0, x+w, 0);
    rim.addColorStop(0, rgba(silver, 0.98));
    rim.addColorStop(0.38, rgba(col, 0.92));
    rim.addColorStop(1, rgba(silver, active ? 1 : 0.83));
    ctx.globalCompositeOperation = 'lighter';
    ctx.strokeStyle = rim;
    ctx.lineWidth = Math.min(length/4, Math.max(1, w*0.047));
    ctx.stroke();
    ctx.restore();
  }

  // Feather the shadow at the front as well as the sides, without a per-key blur.
  let keyShadow;
  function makeKeyShadow() {
    const tile = document.createElement('canvas');
    tile.width = 192; tile.height = 512;
    const ctx = tile.getContext('2d');
    const shadow = ctx.createLinearGradient(0, 0, tile.width, 0);
    shadow.addColorStop(0, '#03061300');
    shadow.addColorStop(0.12, '#03061320');
    shadow.addColorStop(0.24, '#03061396');
    shadow.addColorStop(0.76, '#030613b8');
    shadow.addColorStop(0.9, '#03061325');
    shadow.addColorStop(1, '#03061300');
    ctx.fillStyle = shadow;
    ctx.fillRect(0, 0, tile.width, tile.height);
    ctx.globalCompositeOperation = 'destination-in';
    const fade = ctx.createLinearGradient(0, 432, 0, tile.height);
    fade.addColorStop(0, '#000');
    fade.addColorStop(0.66, '#00000070');
    fade.addColorStop(1, '#00000000');
    ctx.fillStyle = fade;
    ctx.fillRect(0, 0, tile.width, tile.height);
    return tile;
  }

  function lumenFoot(ctx, w, h, depth) {
    const spread = w * (0.47 - 0.25*depth);
    ctx.drawImage(keyShadow ??= makeKeyShadow(), -spread, 0, w+2*spread, h+spread*0.64);
    glow(ctx, w/2, h, w*1.1, spread*1.07, [4,6,17], 0.65);
    glow(ctx, w/2, h, w*0.74, spread*0.38, [4,6,17], 0.82);
    const wall = ctx.createLinearGradient(0, 0, 0, h);
    wall.addColorStop(0, '#272b3d');
    wall.addColorStop(0.42, '#0b0d17');
    wall.addColorStop(0.85, '#181b29');
    wall.addColorStop(1, '#02030a');
    ctx.fillStyle = wall;
    ctx.beginPath();
    ctx.roundRect(0, 0, w, h, [0,0,w*0.09,w*0.09]);
    ctx.fill();
  }

  function lumenFront(ctx, w, drop, black, light, strength) {
    const gap = black ? 0 : Math.min(0.6, w*0.02);
    const radius = Math.min(w*0.09, drop*0.38);
    const edge = ctx.createLinearGradient(0, 0, 0, drop);
    edge.addColorStop(0, black ? '#43495c' : '#c7ccdb');
    edge.addColorStop(0.1, black ? '#262a3a' : '#a4aaba');
    edge.addColorStop(0.63, black ? '#0a0b13' : '#6d7282');
    edge.addColorStop(0.93, black ? '#030408' : '#424758');
    edge.addColorStop(1, black ? '#020306' : '#232836');
    ctx.fillStyle = edge;
    ctx.beginPath();
    ctx.roundRect(gap, -radius, w-2*gap, drop+radius, [0,0,radius,radius]);
    ctx.fill();
    const corners = ctx.createLinearGradient(0, 0, w, 0);
    corners.addColorStop(0, '#0b102496');
    corners.addColorStop(0.075, '#eef3ff26');
    corners.addColorStop(0.2, '#eef3ff00');
    corners.addColorStop(0.84, '#06081800');
    corners.addColorStop(1, '#06081896');
    ctx.fillStyle = corners;
    ctx.fill();
    if (strength > 0.002) {
      ctx.fillStyle = rgba(light.col, strength * 0.51);
      ctx.fill();
    }
  }

  function lumenSurface(ctx, w, front, black, depth, light, strength, time, midi, travel = 0, offset = 0) {
    const base = black ? styles.lumen.black : styles.lumen.white;
    const gap = black ? w*0.024 : Math.min(0.6, w*0.02);
    const radius = Math.min(w*0.088, front*0.065);
    const face = ctx.createLinearGradient(0, 0, 0, front);
    face.addColorStop(0, base[0]);
    face.addColorStop(0.09, black ? '#171a26' : '#939bad');
    face.addColorStop(0.39, base[1]);
    face.addColorStop(0.72, black ? '#10111b' : '#d8dce6');
    face.addColorStop(0.956, base[2]);
    face.addColorStop(0.984, black ? '#1e2130' : '#f1f3fa');
    face.addColorStop(0.993, black ? '#51576b' : '#dce0e9');
    face.addColorStop(1, black ? '#181a25' : '#979db0');
    ctx.fillStyle = face;
    ctx.beginPath();
    if (offset) {
      // Below the neighboring keytops a white key travels straight down its slot.
      const left = gap+offset, right = w-gap+offset;
      const bend = front-Math.max(radius, travel);
      ctx.moveTo(gap, 0);
      ctx.lineTo(w-gap, 0);
      ctx.lineTo(w-gap, bend);
      ctx.lineTo(right, front-radius);
      ctx.quadraticCurveTo(right, front, right-radius, front);
      ctx.lineTo(left+radius, front);
      ctx.quadraticCurveTo(left, front, left, front-radius);
      ctx.lineTo(gap, bend);
      ctx.closePath();
    } else ctx.roundRect(gap, 0, w-2*gap, front, [0,0,radius,radius]);
    ctx.fill();
    ctx.save();
    ctx.clip();
    if (depth) {
      ctx.fillStyle = rgba([9,13,26], depth * (black ? 0.42 : 0.29));
      ctx.fillRect(-w*0.2, 0, w*1.4, front);
    }
    if (strength > 0.002) {
      const shine = ctx.createLinearGradient(0, 0, 0, front);
      shine.addColorStop(0, rgba(silver, strength));
      shine.addColorStop(0.2, rgba(light.col, strength));
      shine.addColorStop(0.83, rgba(light.col, 0.63*strength));
      shine.addColorStop(1, rgba(light.col, 0.96*strength));
      ctx.fillStyle = shine;
      ctx.fillRect(-w*0.2, 0, w*1.4, front);
      refraction(ctx, 0, 0, w, front, time, midi, strength * 0.52);
      const sweep = Math.min(1, light.age / 0.18);
      if (sweep < 1) glow(ctx, w/2, front*(1-(1-sweep)**2), w*0.89, front*0.32, silver, 0.68*(1-sweep)*strength);
    }
    const sides = ctx.createLinearGradient(0, 0, w, 0);
    if (black) {
      sides.addColorStop(0, '#000107');
      sides.addColorStop(0.066, '#e5eaff70');
      sides.addColorStop(0.089, '#b8c3fa34');
      sides.addColorStop(0.16, '#c2ccff13');
      sides.addColorStop(0.56, '#24273905');
      sides.addColorStop(0.89, '#0000084d');
      sides.addColorStop(0.946, '#dbe1fa52');
      sides.addColorStop(1, '#010103');
    } else {
      sides.addColorStop(0, rgba([32,36,52], 0.44+0.34*depth));
      sides.addColorStop(0.048, rgba(silver, 0.58 * (1-depth)));
      sides.addColorStop(0.075, rgba([19,22,42], 0.13*depth));
      sides.addColorStop(0.19, '#c9d0e300');
      sides.addColorStop(0.83, '#494a5500');
      sides.addColorStop(0.97, rgba([27,32,46], 0.24+0.27*depth));
      sides.addColorStop(1, '#1618247a');
    }
    ctx.fillStyle = sides;
    if (offset) {
      ctx.fillRect(0, 0, w, front-travel);
      ctx.transform(1, 0, offset/travel, 1, 0, front-travel);
      ctx.fillRect(0, 0, w, travel);
    } else ctx.fillRect(0, 0, w, front);
    if (black) {
      const gloss = ctx.createLinearGradient(0, front*0.08, w*0.85, front);
      gloss.addColorStop(0, '#c7d2ff08');
      gloss.addColorStop(0.38, '#b4bef126');
      gloss.addColorStop(0.43, '#7c8ab609');
      gloss.addColorStop(1, '#12162100');
      ctx.fillStyle = gloss;
      ctx.fillRect(0,0,w,front);
    }
    ctx.restore();
    if (strength > 0.002) {
      ctx.strokeStyle = rgba(light.col, strength);
      ctx.lineWidth = Math.min(1.8, w*0.066);
      ctx.stroke();
    }
  }

  // Keep the three planes separate so a camera pan only changes their projection.
  // Reuse the backing canvases when the camera zooms.
  const restingKeys = [];
  function keyLayer(tile, width, height, scale, dx, dy) {
    tile.width = Math.ceil(width*scale);
    tile.height = Math.ceil(height*scale);
    const brush = tile.getContext('2d');
    brush.scale(tile.width / width, tile.height / height);
    brush.translate(dx, dy);
    return brush;
  }

  function lumenKey(ctx, x, y, w, h, black, depth, light, time, midi, scale = 2, shear = 0) {
    const travel = h * (black ? 0.11 : 0.067) * depth;
    const lip = black ? 0.17 : 0.11;
    const drop = h * lip - travel;
    const front = h-drop;
    const pad = w*0.64;
    const shift = shear * drop;
    if (!depth && (!light || light.ghosted || light.release >= 0.5)) {
      const cache = restingKeys[Number(black)] ??= {
        surface: document.createElement('canvas'), edge: document.createElement('canvas'),
        foot: black && document.createElement('canvas'),
      };
      // Round up in device pixels so a seek and a continuous zoom use identical tiles.
      const tw = Math.ceil(w*scale/2)*2/scale, th = Math.ceil(h*scale/8)*8/scale;
      if (cache.scale !== scale || cache.w !== tw || cache.h !== th) {
        const p = tw*0.64, d = th*lip;
        if (black) lumenFoot(keyLayer(cache.foot, tw+2*p, th+p, scale, p, 0), tw, th, 0);
        lumenFront(keyLayer(cache.edge, tw, d*1.4, scale, 0, d*0.4), tw, d, black, null, 0);
        lumenSurface(keyLayer(cache.surface, tw, th-d, scale, 0, 0), tw, th-d, black, 0, null, 0);
        cache.w = tw; cache.h = th; cache.scale = scale;
      }
      if (black) ctx.drawImage(cache.foot, x-pad-shift, y, w+2*pad, h+pad);
      ctx.save();
      ctx.transform(1, 0, -shear, 1, x, y+front);
      ctx.drawImage(cache.edge, 0, -drop*0.4, w, drop*1.4);
      ctx.restore();
      ctx.drawImage(cache.surface, x, y, w, front);
      return;
    }
    const strength = light ? light.alpha * (0.57 + 0.43*light.velocity) * Math.exp(-light.release*13) : 0;
    ctx.save();
    ctx.translate(x,y);
    if (black) {
      // The top stays under the strike. The foot recedes towards the camera's center.
      ctx.save();
      ctx.translate(-shift, 0);
      lumenFoot(ctx, w, h, depth);
      ctx.restore();
    }
    // Cancel the keyboard's perspective shear on the vertical face only.
    const offset = black ? 0 : -travel*shear;
    ctx.save();
    ctx.transform(1, 0, -shear, 1, offset, front);
    lumenFront(ctx, w, drop, black, light, strength);
    ctx.restore();
    lumenSurface(ctx, w, front, black, depth, light, strength, time, midi, travel, offset);
    ctx.restore();
  }

  // A single white diffraction pattern can be composited over any hand or track color.
  let starburst;
  function makeStarburst() {
    const tile = document.createElement('canvas');
    tile.width = tile.height = 384;
    const brush = tile.getContext('2d');
    brush.translate(192, 192);
    brush.globalCompositeOperation = 'lighter';
    glow(brush, 0, 0, 87, 87, silver, 0.48);
    glow(brush, 0, 0, 35, 35, silver, 1);
    glow(brush, 0, 0, 32, 27, silver, 1);
    for (let i = 0; i < 12; i++) {
      brush.rotate(Math.PI / 6);
      const length = i % 3 === 0 ? 188 : 140 + 30 * Math.cos(i*8);
      glow(brush, 0, 0, length, 1.3, silver, 0.13);
      brush.beginPath();
      brush.moveTo(0, 0); brush.lineTo(length, -13); brush.lineTo(length, 13); brush.closePath();
      const beam = brush.createLinearGradient(0, 0, length, 0);
      beam.addColorStop(0, 'rgba(255,255,255,0.24)');
      beam.addColorStop(0.6, 'rgba(255,255,255,0.04)');
      beam.addColorStop(1, 'rgba(255,255,255,0)');
      brush.fillStyle = beam; brush.fill();
    }
    return tile;
  }

  function lumenSky(ctx, width, y, time, expression, particles) {
    ctx.save();
    ctx.globalCompositeOperation = 'lighter';
    // Thin folds of light behind the lanes move together with the song clock.
    const tide = 0.02 * Math.sin(time*0.53) - 0.05*expression.bass;
    const veil = ctx.createLinearGradient(0, y*0.38, 0, y);
    veil.addColorStop(0, '#778ee400');
    veil.addColorStop(0.6, '#939dff12');
    veil.addColorStop(1, '#c4cfff00');
    ctx.strokeStyle = veil;
    for (let i = 0; i < 16; i++) {
      const p = i/15;
      ctx.globalAlpha = (1 - p*0.83) * (0.7 + 0.5*expression.energy);
      ctx.lineWidth = 0.7 + 3*p;
      ctx.beginPath();
      ctx.moveTo(0, y*(0.49 + p*0.32 - tide));
      ctx.bezierCurveTo(width*0.31, y*(0.93 + tide + p*0.16), width*0.44, y*(0.70-p*0.31), width*0.62, y*1.02);
      ctx.moveTo(width, y*(0.44 + p*0.41 + tide));
      ctx.bezierCurveTo(width*0.74, y*(1.03 - p*0.35), width*0.68, y*(0.69 - tide + p*0.23), width*0.43, y*1.03);
      ctx.stroke();
    }
    if (particles) {
      ctx.fillStyle = '#e3e9ff';
      for (let i = 1; i <= 155; i++) {
        const phase = i*2.13 + time*0.65;
        const x = width*((i*0.618034)%1) + Math.cos(phase)*4;
        const p = (i*i*0.414214 + time*(0.01 + 0.004*(i%7))) % 1;
        const size = (0.5 + (i%5)*0.23) * Math.min(1.7, width/1060);
        ctx.globalAlpha = Math.sin(p*Math.PI) * (0.31 + 0.25*Math.sin(phase));
        ctx.beginPath(); ctx.arc(x, y*(1-p), size*0.52, 0, Math.PI*2); ctx.fill();
        if (i%11 === 0) {
          ctx.fillRect(x-0.45, y*(1-p)-size*2.4, 0.9, size*4.8);
          ctx.fillRect(x-size*1.7, y*(1-p)-0.45, size*3.4, 0.9);
        }
      }
    }
    ctx.restore();
  }

  function lumenLights(ctx, width, y, time, expression, particles, still, layout) {
    const unit = Math.max(10, layout[21]?.width ?? width/52);
    const t = still ? 0 : time;
    const railSize = Math.max(1.5, unit*0.092);
    ctx.save();
    ctx.globalCompositeOperation = 'lighter';
    const rail = ctx.createLinearGradient(0, y-unit*1.5, 0, y+unit*0.62);
    rail.addColorStop(0, '#b4c3ff00');
    rail.addColorStop(0.55, '#b6c4ff1a');
    rail.addColorStop(0.705, '#f4f6ffa3');
    rail.addColorStop(0.76, '#d9e2ff38');
    rail.addColorStop(1, '#b6c4ff00');
    ctx.fillStyle = rail;
    ctx.fillRect(0, y-unit*1.5, width, unit*2.12);
    ctx.beginPath();
    for (let i = 0; i <= 160; i++) {
      const f = i/160;
      const wave = Math.sin(f*29+t*1.2) + 0.48*Math.sin(f*84-t*1.6);
      ctx.lineTo(f*width, y + railSize*0.16*wave);
    }
    ctx.strokeStyle = 'rgba(190,209,255,0.29)';
    ctx.lineWidth = railSize*2.2;
    ctx.stroke();
    ctx.strokeStyle = '#f5f7ff';
    ctx.lineWidth = railSize;
    ctx.stroke();

    const balance = Math.min(1, Math.sqrt(4 / Math.max(1, Object.keys(expression.keys).length)));
    for (const n in expression.keys) {
      const key = expression.keys[n], kl = layout[n];
      const x = kl.x + kl.width/2;
      const attack = still ? 0 : Math.exp(-key.age*7);
      const power = (0.44 + 0.56*key.velocity) * key.alpha * (0.18 + 0.82*Math.exp(-key.release*13));
      if (power < 0.01) continue;
      const bloom = lumenBloom(key.col);
      ctx.globalAlpha = balance * power * (0.58 + 0.25*attack);
      ctx.drawImage(bloom, 0,160,240,200, x-4*unit,y-unit*10/3,8*unit,unit*20/3);
      const force = power * (0.32 + 0.57*attack) * Math.exp(-key.release*10);
      if (force < 0.01 || still) continue;
      if (!starburst) starburst = makeStarburst();
      const r = unit * (3.3 + key.velocity + attack);
      ctx.save();
      ctx.translate(x, y);
      ctx.rotate(Math.sin(n * 1.43 + t*0.6) * 0.25);
      ctx.globalAlpha = Math.min(1, force*balance);
      ctx.drawImage(starburst, -r, -r, 2*r, 2*r);
      ctx.restore();
    }
    ctx.globalAlpha = 1;
    if (particles && !still) {
      for (const {kl, col, age, seed, note} of expression.strikes.slice(-14)) {
        const count = 6 + Math.round(13*note.velocity);
        for (let i = 0; i < count; i++) {
          const phase = seed*2.17 + i*7.43;
          const p = age / (0.56 + 0.29*Math.sin(phase));
          if (p >= 1) continue;
          const drift = Math.cos(phase*4);
          const x = kl.x + kl.width/2 + unit*(drift*p*2 + Math.sin(phase+p*3)*0.25);
          const height = unit*(1.4+note.velocity)*(1 + 0.65*Math.sin(phase*3));
          const py = y - height*p*(2.2-p*1.3);
          const size = unit*(0.024+0.024*Math.sin(phase*2)**2)*(1-p);
          ctx.fillStyle = rgba(i%3 ? silver : col, (1-p)**1.4);
          ctx.beginPath();
          ctx.ellipse(x, py, size, size*(1 + 3*(1-p)**4), drift*0.73, 0, Math.PI*2);
          ctx.fill();
        }
      }
    }
    ctx.restore();
  }

  // Bake the turbulent plasma once. Animate a second layer over the fixed solar limb.
  const solarRadius = 144;
  let corona, flare, sky;
  function solarTextures() {
    let seed = 129;
    const random = () => (seed = seed * 16807 % 2147483647) / 2147483647;
    const field = Float32Array.from({length: 65536}, random);
    function noise(x, y) {
      const ix = Math.floor(x), iy = Math.floor(y);
      let u = x - ix, v = y - iy;
      u *= u * (3 - 2 * u);
      v *= v * (3 - 2 * v);
      const i = (ix + iy * 256) & 65535;
      return (field[i] * (1 - u) + field[(i + 1) & 65535] * u) * (1 - v) +
        (field[(i + 256) & 65535] * (1 - u) + field[(i + 257) & 65535] * u) * v;
    }
    corona = document.createElement('canvas');
    const size = corona.width = corona.height = 480;
    const brush = corona.getContext('2d');
    const pixels = brush.createImageData(size, size);
    const data = pixels.data;
    for (let y = 0; y < size; y++) {
      for (let x = 0; x < size; x++) {
        const dx = (x + 0.5 - size / 2) / solarRadius, dy = (y + 0.5 - size / 2) / solarRadius;
        const r = Math.sqrt(dx * dx + dy * dy);
        if (r < 1 || r > 1.66) continue;
        const d = Math.max(0, r - 1);
        const u = dx / r, v = dy / r;
        const swirl = noise(dx * 5, dy * 5) + 0.38 * noise(dx * 19, dy * 19);
        const a = u * 18 + 2 * swirl + d * 5, b = v * 18 + swirl - d * 3;
        const fire = noise(a, b) * 0.56 + noise(a * 3, b * 3) * 0.27 + noise(a * 9, b * 9) * 0.17;
        const rays = noise(u * 93 + d * 3, v * 93 + d * 2);
        const hot = Math.pow(Math.abs(u * 0.83 + v * 0.55), 5);
        const light = (0.18 + hot * 0.82) * (0.5 + swirl * 0.8);
        const heat = light * (Math.exp(-d * 8) * fire ** 3 * 9 +
          Math.exp(-d * 3.7) * (0.19 + rays * 0.28) + Math.exp(-d * 65) * 1.45);
        const i = (y * size + x) * 4;
        data[i] = 395 * heat;
        data[i + 1] = 130 * heat ** 1.28;
        data[i + 2] = 61 * heat ** 1.64;
        data[i + 3] = 255 * Math.min(1, (1.66 - r) * 5);
      }
    }
    brush.putImageData(pixels, 0, 0);
    // Fade the moving plasma into the limb so bass hits don't reveal a second hard ring.
    flare = document.createElement('canvas');
    flare.width = flare.height = size;
    const layer = flare.getContext('2d');
    layer.translate(size / 2, size / 2);
    layer.rotate(-0.28);
    layer.drawImage(corona, -size / 2, -size / 2);
    layer.globalCompositeOperation = 'destination-out';
    const mask = layer.createRadialGradient(0, 0, solarRadius, 0, 0, solarRadius * 1.12);
    mask.addColorStop(0, '#000'); mask.addColorStop(1, 'transparent');
    layer.fillStyle = mask;
    layer.fillRect(-size / 2, -size / 2, size, size);
    sky = document.createElement('canvas');
    sky.width = 1600; sky.height = 800;
    const stars = sky.getContext('2d');
    for (let i = 0; i < 1900; i++) {
      const x = random() * sky.width, y = random() * sky.height, s = random() ** 5;
      if (i < 80) glow(stars, x, 700 - x * 0.36 + (random() - 0.5) * 310, 140 + s * 300, 75, [56, 108, 183], 0.045);
      if (s > 0.94) glow(stars, x, y, 6, 6, [132, 194, 255], 0.32);
      stars.fillStyle = 'rgba(214,228,255,' + (0.12 + s * 0.67) + ')';
      stars.fillRect(x, y, 0.85 + s * 1.45, 0.85 + s * 1.45);
    }
  }

  function backdrop(style, w, h, gradient) {
    const layer = document.createElement('canvas');
    layer.width = w; layer.height = Math.ceil(h);
    const ctx = layer.getContext('2d', {alpha: false});
    ctx.fillStyle = gradient;
    ctx.fillRect(0, 0, w, layer.height);
    if (style === 'lumen') {
      ctx.globalCompositeOperation = 'lighter';
      glow(ctx, 0.15*w, h, 0.48*w, 0.85*h, [69,99,173], 0.16);
      glow(ctx, 0.87*w, h, 0.49*w, 0.92*h, [116,81,179], 0.16);
      glow(ctx, 0.52*w, h, 0.46*w, 0.46*h, [133,152,217], 0.1);
    } else if (style === 'symphony') {
      const light = ctx.createLinearGradient(0, 0, w * 0.78, h * 0.56);
      light.addColorStop(0, '#8e532c38'); light.addColorStop(0.24, '#fff7dcb0');
      light.addColorStop(0.41, '#fffdf0cc'); light.addColorStop(0.67, '#fff4d738'); light.addColorStop(1, '#a5612617');
      ctx.fillStyle = light;
      ctx.fillRect(0, 0, w, h);
      paper(ctx, w, h);
    } else if (style === 'supernova') {
      if (!corona) solarTextures();
      const r = Math.min(w * 0.192, h * 0.268);
      ctx.drawImage(sky, 0, 0, w, h);
      ctx.translate(w * 0.71, h * 0.437);
      ctx.globalCompositeOperation = 'lighter';
      glow(ctx, -r * 0.45, r * 0.08, r * 3.25, r * 1.7, [44, 88, 157], 0.34);
      glow(ctx, r, 0, r * 2.7, r * 2.2, [202, 69, 26], 0.16);
      const extent = r * corona.width / solarRadius;
      ctx.globalAlpha = 0.69;
      ctx.drawImage(corona, -extent / 2, -extent / 2, extent, extent);
      ctx.globalAlpha = 1;
      ctx.globalCompositeOperation = 'source-over';
      const disk = ctx.createRadialGradient(0, 0, r * 0.65, 0, 0, r);
      disk.addColorStop(0, '#03040a'); disk.addColorStop(0.93, '#080a12'); disk.addColorStop(1, '#352227');
      ctx.fillStyle = disk;
      ctx.beginPath(); ctx.arc(0, 0, r, 0, Math.PI * 2); ctx.fill();
      const rim = ctx.createLinearGradient(-r, -r, r, r);
      rim.addColorStop(0, '#ffedbc'); rim.addColorStop(0.31, '#ff9348'); rim.addColorStop(0.48, '#815547');
      rim.addColorStop(0.6, '#ffa152'); rim.addColorStop(1, '#fff1c6');
      ctx.strokeStyle = rim;
      ctx.lineWidth = Math.max(0.9, r * 0.012);
      ctx.stroke();
    }
    return layer;
  }

  function eclipse(ctx, w, h, time, energy, bass, wave) {
    const r = Math.min(w * 0.192, h * 0.268);
    const x = w * 0.71, y = h * 0.437;
    ctx.save();
    ctx.translate(x, y);
    ctx.globalCompositeOperation = 'lighter';
    const extent = r * corona.width / solarRadius;
    ctx.save();
    ctx.globalAlpha = 0.12 + energy * 0.87;
    const size = extent * (1 + bass * 0.11 + 0.018 * Math.sin(time * 0.58));
    ctx.drawImage(flare, -size / 2, -size / 2, size, size);
    ctx.restore();
    const a = 0.57 + 0.08 * Math.sin(time * 0.35);
    const fx = -Math.cos(a) * r, fy = -Math.sin(a) * r;
    glow(ctx, fx, fy, r * 0.65, r * 0.65, [255, 101, 38], 0.44 + energy * 0.44);
    glow(ctx, fx, fy, r * 0.22, r * 0.22, [255, 203, 131], 0.92);
    glow(ctx, fx, fy, r * (0.7 + energy), r * 0.018, [255, 212, 135], 0.7);
    if (wave) {
      const angle = a - Math.PI + wave.progress * Math.PI * 2;
      glow(ctx, Math.cos(angle) * r, Math.sin(angle) * r, r * 0.52, r * 0.52, [255, 144, 68], wave.strength);
    }
    ctx.restore();
  }

  function manuscript(ctx, w, h, energy, time, particles) {
    glow(ctx, w * 0.43, h, w * 0.8, h * 1.24, [255, 170, 54], 0.025 + energy * 0.21);
    if (!particles) return;
    ctx.save();
    for (let i = 0; i < 65; i++) {
      const x = (i * 0.618 % 1) * w + 9 * Math.sin(time * 0.37 + i);
      const p = (i * 0.271 + time * (0.018 + 0.004 * (i % 5))) % 1;
      const r = (i % 6 ? 1.4 : 7) * Math.min(1, h / 420);
      ctx.fillStyle = i % 4 ? '#ffffff' : '#c38e37';
      ctx.globalAlpha = Math.sin(Math.PI * p) * (r > 3 ? 0.19 : 0.48);
      ctx.beginPath(); ctx.arc(x, (1 - p) * h, r, 0, Math.PI * 2); ctx.fill();
    }
    ctx.restore();
  }

  function arrangeStaff(notes, handFor, header) {
    const ppq = header?.ppq || 480;
    const lanes = [[], []];
    for (const n of notes) {
      const hand = handFor(n);
      const upper = hand ? hand === 'right' : n.midi >= 60;
      const lane = lanes[upper ? 0 : 1];
      const beat = Math.round((n.ticks == null ? n.start * 2 : n.ticks / ppq) * 4) / 4;
      let chord = lane.at(-1);
      // An unassigned note uses the nearest clef without inheriting a muted hand.
      if (chord?.beat === beat && chord.hand !== hand) chord = lane.at(-2);
      if (!chord || chord.beat !== beat || chord.hand !== hand) {
        chord = {beat, heads: [], duration: 0, hand, start: n.start, end: n.end, velocity: 0};
        lane.push(chord);
      }
      const pc = n.midi % 12;
      const pitch = Math.floor(n.midi / 12) * 7 + [0,0,1,1,2,3,3,4,4,5,5,6][pc];
      const y = (upper ? 41 : 29) - pitch;
      if (!chord.heads.some(head => head.y === y)) chord.heads.push({y, sharp: [1,3,6,8,10].includes(pc)});
      chord.duration = Math.max(chord.duration, n.durationTicks == null ? (n.end - n.start) * 2 : n.durationTicks / ppq);
      chord.end = Math.max(n.end, chord.end);
      chord.velocity = Math.max(chord.velocity, n.velocity);
    }
    for (const lane of lanes) {
      for (const chord of lane) {
        chord.heads.sort((a, b) => a.y - b.y);
        chord.top = chord.heads[0].y;
        chord.bottom = chord.heads.at(-1).y;
        chord.up = chord.top + chord.bottom >= 0;
      }
      for (let i = 0; i < lane.length; i++) {
        const a = lane[i], b = lane[i + 1];
        if (!b || b.hand !== a.hand || a.duration >= 0.85 || b.duration >= 0.85 ||
            b.beat - a.beat > 0.5 || Math.floor(a.beat) !== Math.floor(b.beat)) continue;
        a.up = b.up = a.top + b.top + a.bottom + b.bottom >= 0;
        const edge = a.up ? Math.min(a.top, b.top) - 6 : Math.max(a.bottom, b.bottom) + 6;
        a.beam = b.beam = edge;
        a.join = b.beat - a.beat;
        i++;
      }
    }
    return lanes;
  }

  function parseHex(hex) {
    if (typeof hex !== 'string' || !/^#[0-9a-f]{6}$/i.test(hex)) return null;
    return [parseInt(hex.slice(1, 3), 16), parseInt(hex.slice(3, 5), 16), parseInt(hex.slice(5, 7), 16)];
  }

  function staff(ctx, w, h, time, lanes, header, enabled, dark = false, sheetStyle = 'classic', motionTime = null, hitColor = null) {
    const step = Math.min(h / 54, w / 128, 10);
    const beat = header ? header.secondsToTicks(time) / header.ppq : time * 2;
    const spacing = step * 15;
    const cursor = w * 0.24;
    const ink = dark ? '244,235,218' : '80,53,34';
    const drawn = sheetStyle === 'sketch';
    const sketchFrame = drawn && motionTime != null ? Math.floor(motionTime * 8) : 0;
    const hitRgb = parseHex(hitColor);
    ctx.save();
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    ctx.lineWidth = Math.max(0.6, step * (drawn ? 0.14 : 0.11));
    ctx.textBaseline = 'middle';
    ctx.textAlign = 'center';
    const line = (x, y, x2, y2, seed = 0) => {
      ctx.beginPath();
      if (!drawn) {
        ctx.moveTo(x, y);
        ctx.lineTo(x2, y2);
        ctx.stroke();
        return;
      }
      const dx = x2 - x, dy = y2 - y;
      const dist = Math.hypot(dx, dy);
      const segs = Math.max(2, Math.min(18, Math.ceil(dist / 42)));
      const nx = dist ? -dy / dist : 0, ny = dist ? dx / dist : 0;
      const amp = Math.min(1.15, Math.max(0.18, dist * 0.012));
      for (let s = 0; s <= segs; s++) {
        const u = s / segs;
        const jitter = s === 0 || s === segs ? 0 : Math.sin(seed * 7.13 + s * 2.91 + sketchFrame * 1.73) * amp;
        const px = x + dx * u + nx * jitter;
        const py = y + dy * u + ny * jitter;
        if (s === 0) ctx.moveTo(px, py); else ctx.lineTo(px, py);
      }
      ctx.stroke();
    };
    const drawSketchClef = (isBass, cx, midY) => {
      ctx.save();
      ctx.translate(cx, midY);
      ctx.scale(step, step);
      ctx.strokeStyle = 'rgba(' + ink + ',' + (dark ? 0.22 : 0.24) + ')';
      ctx.fillStyle = 'rgba(' + ink + ',' + (dark ? 0.22 : 0.24) + ')';
      for (let pass = 0; pass < 2; pass++) {
        const jx = Math.sin(sketchFrame * 1.73 + pass * 3.1 + (isBass ? 5 : 1)) * 0.12;
        const jy = Math.cos(sketchFrame * 1.37 + pass * 2.3 + (isBass ? 7 : 2)) * 0.12;
        ctx.lineWidth = pass === 0 ? 0.34 : 0.18;
        ctx.beginPath();
        if (isBass) {
          ctx.moveTo(-1.3 + jx, -2.0 + jy);
          ctx.bezierCurveTo(-1.7 + jx, -3.5 + jy, 1.3 + jx, -4.1 + jy, 1.7 + jx, -1.7 + jy);
          ctx.bezierCurveTo(2.0 + jx, 0.5 + jy, 0.1 + jx, 2.3 + jy, -1.7 + jx, 3.2 + jy);
          ctx.stroke();
          if (pass === 0) {
            ctx.beginPath(); ctx.arc(-1.2 + jx, -2.0 + jy, 0.48, 0, Math.PI * 2); ctx.fill();
            ctx.beginPath(); ctx.arc(2.65 + jx, -2.9 + jy, 0.38, 0, Math.PI * 2); ctx.fill();
            ctx.beginPath(); ctx.arc(2.65 + jx, -0.9 + jy, 0.38, 0, Math.PI * 2); ctx.fill();
          }
        } else {
          ctx.moveTo(0.2 + jx, 2.2 + jy);
          ctx.bezierCurveTo(-1.4 + jx, 2.1 + jy, -1.8 + jx, 0.2 + jy, -0.3 + jx, -0.4 + jy);
          ctx.bezierCurveTo(1.2 + jx, -1.0 + jy, 2.0 + jx, 1.0 + jy, 0.6 + jx, 2.3 + jy);
          ctx.bezierCurveTo(-1.2 + jx, 3.6 + jy, -2.6 + jx, 0.9 + jy, -1.1 + jx, -1.9 + jy);
          ctx.bezierCurveTo(0.1 + jx, -4.2 + jy, 1.4 + jx, -6.2 + jy, 0.5 + jx, -7.2 + jy);
          ctx.bezierCurveTo(-0.4 + jx, -8.0 + jy, -0.9 + jx, -5.8 + jy, -0.2 + jx, -3.2 + jy);
          ctx.lineTo(0.4 + jx, 5.1 + jy);
          ctx.bezierCurveTo(0.5 + jx, 6.4 + jy, -0.9 + jx, 6.7 + jy, -1.2 + jx, 5.7 + jy);
          ctx.stroke();
        }
      }
      ctx.restore();
    };
    const drawSketchRest = (cx, midY, seed) => {
      ctx.save();
      ctx.translate(cx, midY);
      ctx.scale(step, step);
      ctx.strokeStyle = 'rgba(' + ink + ',0.18)';
      ctx.lineWidth = 0.28;
      const j = Math.sin(seed * 4.1 + sketchFrame * 1.73) * 0.1;
      ctx.beginPath();
      ctx.moveTo(-0.6 + j, -2.6);
      ctx.lineTo(0.7 - j, -1.0);
      ctx.lineTo(-0.7 + j, 0.6);
      ctx.lineTo(0.6 - j, 1.9);
      ctx.quadraticCurveTo(-0.9 + j, 2.2, -0.2, 3.1);
      ctx.stroke();
      ctx.restore();
    };
    for (let lane = 0; lane < 2; lane++) {
      const mid = h * 0.445 + step * (lane ? 8 : -8);
      ctx.strokeStyle = 'rgba(' + ink + ',' + (drawn ? 0.18 : 0.14) + ')';
      ctx.fillStyle = 'rgba(' + ink + ',' + (dark ? 0.18 : 0.2) + ')';
      for (let j = -4; j <= 4; j += 2) line(0, mid + step * j, w, mid + step * j, lane * 13 + j);
      if (drawn) {
        drawSketchClef(!!lane, step * 4, mid);
      } else {
        ctx.font = step * (lane ? 9.4 : 11.5) + 'px Georgia,serif';
        ctx.fillText(lane ? '𝄢' : '𝄞', step * 4, mid);
      }
      const groups = lanes[lane];
      let lo = 0, hi = groups.length;
      while (lo < hi) {
        const index = (lo + hi) >> 1;
        if (groups[index].beat < beat - cursor / spacing - 1) lo = index + 1;
        else hi = index;
      }
      ctx.save();
      ctx.beginPath(); ctx.rect(step * 8, 0, w - step * 8, h); ctx.clip();
      const endBeat = beat + (w - cursor) / spacing;
      const from = Math.max(0, Math.ceil(beat - cursor / spacing));
      ctx.strokeStyle = 'rgba(' + ink + ',' + (drawn ? 0.2 : 0.16) + ')';
      ctx.fillStyle = 'rgba(' + ink + ',0.15)';
      ctx.font = step * 6 + 'px Georgia,serif';
      let next = lo;
      for (let k = from; k <= endBeat; k++) {
        const x = cursor + (k - beat) * spacing;
        const measure = header ? header.ticksToMeasures(k * header.ppq) : k / 4;
        if (Math.abs(measure - Math.round(measure)) < 0.001) line(x - step * 2.8, mid - step * 4, x - step * 2.8, mid + step * 4, k + lane * 31);
        while (next < groups.length && groups[next].beat < k) next++;
        const prev = groups[next - 1];
        if (prev && groups[next] && prev.beat + prev.duration <= k && groups[next].beat >= k + 1) {
          if (drawn) drawSketchRest(x, mid, k + lane * 17);
          else ctx.fillText('𝄽', x, mid);
        }
      }
      for (let i = lo; i < groups.length; i++) {
        const a = groups[i];
        const x = cursor + (a.beat - beat) * spacing;
        if (x > w + step * 2) break;
        const active = time >= a.start && time < a.end && enabled[a.hand] !== false;
        ctx.save();
        ctx.globalAlpha = Math.max(0, Math.min(1, (x - step * 8) / (w * 0.07), (w - x) / (w * 0.09)));
        ctx.translate(x, mid);
        ctx.scale(step, step);
        ctx.lineWidth = drawn ? 0.2 : 0.16;
        if (active) glow(ctx, 0, (a.top + a.bottom) / 2, 4.5, 5, hitRgb ?? [247, 171, 62], 0.24 * a.velocity);
        ctx.strokeStyle = ctx.fillStyle = active
          ? (hitRgb ? rgba(hitRgb, dark ? 0.68 : 0.74) : (dark ? '#ffd892a0' : '#ac651fa3'))
          : 'rgba(' + ink + ',' + (a.end <= time ? 0.095 : 0.195) + ')';
        for (let j = 0; j < a.heads.length; j++) {
          const head = a.heads[j], y = head.y;
          const side = j && a.heads[j - 1].y === y - 1 ? (a.up ? 2 : -2) : 0;
          if (head.sharp) {
            if (drawn) {
              const sx = side - 2.2;
              line(sx - 0.35, y - 1.45, sx - 0.35, y + 1.45, i + j + 1);
              line(sx + 0.35, y - 1.55, sx + 0.35, y + 1.35, i + j + 2);
              line(sx - 0.9, y - 0.25, sx + 0.9, y - 0.7, i + j + 3);
              line(sx - 0.9, y + 0.7, sx + 0.9, y + 0.25, i + j + 4);
            } else {
              ctx.font = '3.6px Georgia,serif';
              ctx.fillText('♯', side - 2.2, y);
            }
          }
          for (let n = 6; n <= Math.abs(y); n += 2) line(-1.7, Math.sign(y) * n, 1.7, Math.sign(y) * n, i + j + n);
          ctx.beginPath(); ctx.ellipse(side, y, 1.14, 0.83, -0.34, 0, Math.PI * 2);
          if (drawn) {
            if (a.duration < 1.85) {
              ctx.save(); ctx.globalAlpha *= 0.42; ctx.fill(); ctx.restore();
            }
            ctx.stroke();
            const wobble = Math.sin(i * 3.7 + j * 5.1 + sketchFrame * 1.73) * 0.12;
            ctx.beginPath(); ctx.ellipse(side + wobble, y - wobble * 0.6, 1.08, 0.78, -0.28, 0, Math.PI * 2);
            ctx.stroke();
          } else if (a.duration >= 1.85) ctx.stroke(); else ctx.fill();
        }
        if (a.duration < 3.85) {
          const dir = a.up ? 1 : -1, sx = dir * 1.01;
          const tip = a.beam ?? (a.up ? a.top - 6.5 : a.bottom + 6.5);
          line(sx, a.up ? a.bottom : a.top, sx, tip, i * 11 + lane);
          if (a.join) {
            ctx.lineWidth = 0.8;
            line(sx, tip, sx + a.join * 15, tip, i * 17 + lane);
            if (a.join <= 0.25) line(sx, tip + dir * 1.45, sx + a.join * 15, tip + dir * 1.45, i * 19 + lane);
          } else if (a.duration < 0.85 && a.beam == null) {
            ctx.beginPath(); ctx.moveTo(sx, tip);
            ctx.bezierCurveTo(sx + 0.3, tip + dir * 1.5, sx + 2.7, tip + dir * 1.5, sx + 1.6, tip + dir * 4.4);
            ctx.quadraticCurveTo(sx + 1.9, tip + dir * 2.6, sx, tip + dir * 1.5);
            if (drawn) ctx.stroke(); else ctx.fill();
          }
        }
        ctx.restore();
      }
      ctx.restore();
    }
    ctx.restore();
  }

  function atmosphere(ctx, w, h, time, energy, bass, particles, strikes, [left, right]) {
    // Sample each impact across the keyboard. Wider, higher crests follow harder strikes.
    const steps = 96;
    const lift = new Float32Array(steps + 1);
    for (const {kl, age, note} of strikes) {
      const center = (kl.x + kl.width / 2) / w;
      const radius = 0.07 + note.velocity * 0.1 + age * 0.24;
      const strength = note.velocity ** 2 * (1 - Math.exp(-age * 12)) * (1 - age) ** 2;
      for (let i = 0; i < lift.length; i++) {
        const d = (i / steps - center) / radius;
        lift[i] += strength / (1 + d * d) ** 2;
      }
    }
    for (let i = 0; i < lift.length; i++) lift[i] = 1 - Math.exp(-lift[i] * 1.8);

    glow(ctx, w * 0.5, h * 0.78, w * (0.78 + bass * 0.22), h * (0.95 + energy * 0.55),
      [255, 152, 91], energy * 0.21);

    ctx.save();
    ctx.globalCompositeOperation = 'lighter';
    for (let layer = 0; layer < 3; layer++) {
      const start = w * (0.36 - layer * 0.14);
      const tint = ctx.createLinearGradient(start, 0, start + w * 0.56, 0);
      tint.addColorStop(0, rgba(left, 1));
      tint.addColorStop(1, rgba(right, 1));
      ctx.strokeStyle = tint;
      const phase = time * (0.48 + layer * 0.15) + layer * 2.2;
      for (let j = 0; j < 20; j++) {
        const f = j / 19;
        ctx.beginPath();
        for (let i = 0; i < lift.length; i++) {
          const u = i / steps;
          const fold = Math.sin(9 * u + phase + f * 1.4) + 0.48 * Math.sin(14 * u - phase + f);
          const height = 0.14 + layer * 0.026 + energy * 0.14 + lift[i] * (0.32 - layer * 0.055)
            + fold * (0.046 + energy * 0.055 + bass * 0.027) - f * 0.13;
          ctx.lineTo(w * u, h * (1 - height));
        }
        ctx.lineWidth = Math.max(1, h * (0.0025 + f * 0.035));
        ctx.globalAlpha = (0.2 + energy * 0.38) * (j === 0 ? 1 : 0.17 * (1 - f) ** 2);
        ctx.stroke();
      }
    }
    ctx.restore();
    if (!particles) return;
    // Seed the dust so seeking and offline renders land on the same frame.
    let seed = 517;
    const random = () => (seed = seed * 16807 % 2147483647) / 2147483647;
    for (let i = 0; i < 160; i++) {
      const depth = random();
      const x = w * random() + Math.sin(i + time * 0.32) * h * 0.012;
      const y = h * (1 - (random() + time * (0.009 + depth * 0.02)) % 1);
      const size = h * (0.002 + depth * depth * 0.007);
      glow(ctx, x, y, size, size, [255, 237, 212], (0.04 + random() * 0.14) * (0.8 + energy));
    }
  }

  // Each sounding key casts light in its own hand/track color. Chords spread along the felt.
  function resonance(ctx, x, y, width, height, key, energy, bass, particles) {
    const power = key.velocity ** 2;
    const attack = Math.exp(-key.age * 5);
    const strength = key.alpha * (0.12 + power * 0.58 + attack * 0.18);
    const rise = Math.min(height * 0.7, width * (3 + 6 * power + 5 * attack));
    glow(ctx, x, y, width * (3 + energy * 3), rise, key.col, strength * 0.48);
    glow(ctx, x, y, width * 0.92, rise, key.col, strength * 0.6);
    glow(ctx, x, y, width * (4 + bass * 6), width * 0.43, key.col, strength);
    if (!particles || key.age < 0.22) return;
    // Stagger a few slower sparks through sustained notes and pedal releases.
    for (let i = 0; i < 3 + 7 * power; i++) {
      const elapsed = key.age - 0.22 - i * 0.11;
      if (elapsed < 0) break;
      const p = elapsed % 1;
      const dx = Math.sin(x + i * 2.4 + p * 2) * (0.37 + p * 1.1);
      ctx.fillStyle = rgba(key.col, strength * (1 - p));
      ctx.beginPath();
      ctx.arc(x + width * dx, y - rise * p * (0.6 + 0.22 * Math.sin(i)), 0.7 + power, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  function fountain(ctx, x, y, width, color, velocity, pitch, age, seed) {
    const power = velocity ** 2;
    const count = Math.round(6 + power * (pitch > 65 ? 28 : 22));
    for (let i = 0; i < count; i++) {
      const phase = seed * 2.34 + i * 7.17;
      const p = age / (0.69 + 0.3 * Math.sin(phase));
      if (p >= 1) continue;
      const drift = Math.sin(phase * 4.73);
      const size = 0.55 + 1.15 * Math.cos(phase * 1.71) ** 2;
      const speed = width * (2 + power * 10) * (0.38 + 0.62 * Math.cos(phase * 2.63) ** 2);
      const px = x + width * (drift * (0.2 + p * (2 + 2 * power)) + Math.sin(phase + p * 6) * p * 0.45);
      const py = y - speed * p * (2 - p);
      ctx.globalAlpha = (1 - p) * (0.52 + power * 0.47);
      ctx.fillStyle = i % 4 ? rgba(color, 1) : '#f5fbff';
      ctx.beginPath();
      ctx.ellipse(px, py, size, size + 3 * power * (1 - p) ** 5, drift * 0.45, 0, Math.PI * 2);
      ctx.fill();
      if (i % 5 === 0) glow(ctx, px, py, size * 5, size * 5, color, 0.5);
    }
  }

  function strike(ctx, style, x, y, width, color, velocity, age, pitch, seed, particles) {
    const solar = style !== 'symphony';
    const force = 0.3 + velocity * 0.7;
    const flash = Math.max(0, 1 - age / 0.32) ** 2 * force;
    const amber = [255, 174, 65];
    ctx.save();
    if (solar) ctx.globalCompositeOperation = 'lighter';
    if (flash > 0) {
      glow(ctx, x, y, width * 2, width * 2.25, solar ? color : amber, flash * 0.78);
      glow(ctx, x, y - 1, width * (solar ? 4.5 : 2), 4, [255, 244, 204], flash);
    }
    if (particles && style === 'resonance') {
      fountain(ctx, x, y, width, color, velocity, pitch, age, seed);
    } else if (particles) {
      const count = solar ? Math.ceil((4 + velocity * 6) * (pitch > 67 ? 1.4 : 1)) : Math.ceil(velocity * 5);
      for (let i = 0; i < count; i++) {
        const phase = i * 17.37 + seed * 9.7;
        const p = age / (0.65 + 0.34 * Math.sin(phase));
        if (p >= 1) continue;
        const drift = Math.cos(phase * 3.68);
        const travel = 1 - (1 - p) ** 2;
        const px = x + width * (drift * travel * (solar ? 2.1 : 0.93) + Math.sin(phase + p * 4) * 0.24);
        const py = y - width * force * (1.8 + 4.2 * Math.abs(Math.sin(phase * 1.4))) * travel;
        ctx.globalAlpha = (1 - p) ** 1.25 * force;
        if (solar) {
          ctx.strokeStyle = i % 3 ? rgba(color, 1) : '#ffcc8c';
          ctx.lineWidth = 0.9 + (i % 3) * 0.45;
          ctx.beginPath(); ctx.moveTo(px, py);
          ctx.lineTo(px - drift * 3 * (1 - p), py + 1 + 7 * (1 - p) ** 3); ctx.stroke();
        } else {
          ctx.fillStyle = i % 2 ? '#b67719' : '#ffcc59';
          ctx.beginPath();
          ctx.ellipse(px, py, 1.4 + Math.sin(phase + p * 9), 3.1, phase + p * 4, 0, Math.PI * 2);
          ctx.fill();
        }
      }
    }
    ctx.restore();
  }

  function keyLight(ctx, style, x, y, w, h, key, isBlack) {
    const solar = style !== 'symphony';
    const color = key.col;
    ctx.save();
    ctx.globalAlpha = (key.ghosted ? 0.16 : key.alpha) * (0.58 + 0.42 * key.velocity);
    const reflection = ctx.createLinearGradient(x, y, x, y + h);
    reflection.addColorStop(0, rgba(color, 1));
    reflection.addColorStop(0.45, rgba(color, solar ? 0.85 : 0.58));
    reflection.addColorStop(0.94, rgba(color, isBlack ? 0.45 : 0.24));
    reflection.addColorStop(1, rgba(color, 0.92));
    ctx.fillStyle = reflection;
    ctx.fillRect(x + 0.6, y, w - 1.2, h - 1);
    if (!key.ghosted) {
      ctx.fillStyle = solar ? rgba(color, 1) : '#fbd688';
      ctx.fillRect(x + 1, y + h - 5, w - 2, 2);
      if (key.age < 0.38) {
        const p = key.age / 0.38;
        glow(ctx, x + w / 2, y + h * (1 - (1 - p) ** 2), w * 0.78, h * 0.37, solar ? [210, 243, 255] : [255, 232, 148], (1 - p) * 0.92);
      }
    }
    ctx.restore();
  }

  // Keep the silhouette inside the MIDI lane, including very short black-key notes.
  function ribbon(ctx, x, y, w, h, color, velocity, active) {
    const foot = Math.min(h * 0.35, w * 0.56);
    const bend = Math.min(h * 0.25, w * 1.7);
    ctx.beginPath();
    ctx.moveTo(x + w * 0.08, y + foot * 0.55);
    ctx.quadraticCurveTo(x + w * 0.54, y + foot * 0.68, x + w * 0.92, y);
    ctx.bezierCurveTo(x + w * 0.75, y + bend, x + w, y + h - bend, x + w, y + h - foot);
    ctx.quadraticCurveTo(x + w * 0.9, y + h - foot * 0.25, x + w * 0.42, y + h);
    ctx.quadraticCurveTo(x, y + h - foot * 0.12, x, y + h - foot * 0.6);
    ctx.bezierCurveTo(x + w * 0.08, y + h - bend, x + w * 0.2, y + bend, x + w * 0.08, y + foot * 0.55);
    ctx.closePath();
    const silk = ctx.createLinearGradient(x, y, x + w, y);
    const ink = color.map((v, i) => Math.round(v * 0.55 + [19, 7, 12][i]));
    silk.addColorStop(0, '#976029');
    silk.addColorStop(0.08, '#ffdc90');
    silk.addColorStop(0.14, rgba(ink, 1));
    silk.addColorStop(0.42, rgba(color, 1));
    silk.addColorStop(0.86, rgba(ink, 1));
    silk.addColorStop(0.95, '#f9ce7d');
    silk.addColorStop(1, '#d59643');
    ctx.fillStyle = silk;
    ctx.fill();
    ctx.lineJoin = 'round';
    ctx.lineWidth = Math.min(2.5, w * 0.046, h * 0.18);
    ctx.strokeStyle = active ? '#ffda7b' : '#90551b99';
    ctx.stroke();
    ctx.clip();
    const fold = ctx.createLinearGradient(x, y, x + Math.min(w, h * 0.45), y + h);
    fold.addColorStop(0, '#431b222e');
    fold.addColorStop(0.26, 'rgba(255,245,223,' + (0.14 + 0.21 * velocity) + ')');
    fold.addColorStop(0.5, '#23132833');
    fold.addColorStop(0.88, '#ffc87700');
    fold.addColorStop(1, '#ffe3a9');
    ctx.fillStyle = fold;
    ctx.fillRect(x, y, w, h);
    ctx.strokeStyle = '#fff3c88c';
    ctx.lineWidth = Math.min(1.8, w * 0.032);
    ctx.beginPath();
    ctx.moveTo(x + w * 0.17, y);
    ctx.bezierCurveTo(x + w * 0.29, y + bend, x + w * 0.17, y + h - bend, x + w * 0.09, y + h);
    ctx.stroke();
  }

  function comet(ctx, x, y, w, h, color, velocity, active) {
    const cx = x + w / 2, bottom = y + h;
    const tip = Math.min(w * 0.62, h * 0.34);
    glow(ctx, cx, y + h * 0.56, w * 1.1, h * 0.48, color, active ? 0.55 : 0.19 + 0.26 * velocity);
    glow(ctx, cx, bottom - tip, w * 1.25, Math.min(w * 1.52, h), color, 0.18 + 0.24 * velocity);
    ctx.beginPath();
    ctx.moveTo(cx, y);
    ctx.quadraticCurveTo(x + w * 0.85, y + h * 0.64, x + w, bottom - tip);
    ctx.lineTo(cx, bottom);
    ctx.lineTo(x, bottom - tip);
    ctx.quadraticCurveTo(x + w * 0.15, y + h * 0.64, cx, y);
    ctx.closePath();
    ctx.strokeStyle = 'rgba(8,14,28,0.6)';
    ctx.lineJoin = 'round';
    ctx.lineWidth = Math.min(w * 0.13, h * 0.21, 4);
    ctx.stroke();
    const tail = ctx.createLinearGradient(0, y, 0, bottom);
    tail.addColorStop(0, rgba(color, 0.28));
    tail.addColorStop(0.55, rgba(color, active ? 1 : 0.8));
    tail.addColorStop(1, rgba(color, 1));
    ctx.fillStyle = tail;
    ctx.fill();
    ctx.strokeStyle = tail;
    ctx.lineWidth = Math.min(2, w * 0.044, h * 0.15);
    ctx.stroke();
    const core = ctx.createLinearGradient(0, y, 0, bottom);
    core.addColorStop(0, '#ffffff00');
    core.addColorStop(0.48, '#ffffff33');
    core.addColorStop(0.84, 'rgba(255,255,255,' + (0.16 + velocity * 0.37) + ')');
    core.addColorStop(1, '#fff8ea');
    ctx.fillStyle = core;
    ctx.beginPath();
    ctx.moveTo(cx, y);
    ctx.quadraticCurveTo(cx + w * 0.05, y + h * 0.56, cx + w * 0.21, bottom - tip);
    ctx.lineTo(cx, bottom);
    ctx.lineTo(cx - w * 0.21, bottom - tip);
    ctx.quadraticCurveTo(cx - w * 0.05, y + h * 0.56, cx, y);
    ctx.fill();
    ctx.fillStyle = core;
    ctx.beginPath();
    ctx.moveTo(cx, y + h * 0.48);
    ctx.lineTo(x + w, bottom - tip);
    ctx.lineTo(cx, bottom);
    ctx.fill();
    ctx.fillStyle = '#fff9f1';
    ctx.beginPath();
    ctx.moveTo(x, bottom - tip);
    ctx.lineTo(cx, bottom - tip * 0.43);
    ctx.lineTo(x + w, bottom - tip);
    ctx.lineTo(cx, bottom);
    ctx.fill();
  }

  // Reuse small sprites in dense passages. Never stretch a tile beyond its pixel resolution.
  const sprites = new Map();
  function drawSprite(ctx, style, x, y, width, height, color, velocity, active) {
    const w = 32;
    const h = Math.max(2, Math.ceil(w * height / width));
    const draw = style === 'symphony' ? ribbon : comet;
    if (width > w || h > 768 || width * (ctx.getTransform?.()?.a ?? 1) > w) {
      ctx.save();
      draw(ctx, x, y, width, height, color, velocity, active);
      ctx.restore();
      return;
    }
    const shade = Math.round(velocity * 5);
    const key = [style, h, color, shade, active].join(':');
    let tile = sprites.get(key);
    const pad = style === 'supernova' ? 40 : 2;
    if (!tile) {
      tile = document.createElement('canvas');
      tile.width = w + pad * 2;
      tile.height = h + pad * 2;
      draw(tile.getContext('2d'), pad, pad, w, h, color, shade / 5, active);
      if (sprites.size >= 128) sprites.delete(sprites.keys().next().value);
      sprites.set(key, tile);
    }
    const px = pad * width / w, py = pad * height / h;
    ctx.drawImage(tile, x - px, y - py, width + px * 2, height + py * 2);
  }

  function note(ctx, styleId, x, y, width, height, color, velocity, active, seed = 0, motion = null, paper = false) {
    styleId = normalize(styleId);
    if (styleId === 'lumen') {
      lumenNote(ctx, x, y, width, height, color, velocity, active,
        motion ?? {time: 0, playheadY: y + height, midi: seed}, paper);
      return;
    }
    if (styleId === 'symphony' || styleId === 'supernova') {
      drawSprite(ctx, styleId, x, y, width, height, color, velocity, active);
      return;
    }
    ctx.save();
    // Eight drawings per second gives crayon a gentle stop-motion feel.
    // The caller freezes this clock on pause and omits motion when reduced.
    const sketchFrame = motion ? Math.floor(motion.time * 8) : 0;
    const phase = seed * 7.13 + sketchFrame * 1.73;
    if (styleId === 'sketch' && motion) {
      const sway = Math.min(0.8, width * 0.07);
      ctx.translate(Math.sin(phase) * sway, Math.cos(phase * 0.7) * 0.45);
    }
    const radius = Math.min(10, width * 0.19, height / 2);
    ctx.beginPath();
    if (styleId === 'sketch') {
      ctx.lineJoin = 'round';
      sketchShape(ctx,x,y,width,height,phase);
    } else {
      ctx.roundRect(x, y, width, height, radius);
    }
    if (paper && color[0]*0.299 + color[1]*0.587 + color[2]*0.114 > 165) {
      ctx.strokeStyle = '#31223799';
      ctx.lineWidth = 2.6;
      ctx.stroke();
    }
    if (styleId === 'sketch') {
      const wash = ctx.createLinearGradient(x, y, x + width, y);
      wash.addColorStop(0, rgba(color, active ? 0.42 : 0.22));
      wash.addColorStop(0.58, rgba(color, active ? 0.19 : 0.08));
      wash.addColorStop(1, rgba(color, active ? 0.35 : 0.16));
      ctx.fillStyle = wash;
      ctx.fill();
      ctx.strokeStyle = rgba(color, 0.83);
      ctx.lineWidth = Math.min(2.4, 1.15 + width * 0.024);
      ctx.stroke();
      ctx.clip();
      if (width > 18 && height > 10) {
        const inset = Math.min(3.5, width * 0.09, height * 0.18);
        sketchShape(ctx,x+inset,y+inset,width-inset*2,height-inset*2,phase+1.7);
        ctx.lineWidth = 0.85;
        ctx.strokeStyle = rgba(color, 0.48);
        ctx.stroke();
      }
      ctx.strokeStyle = rgba(color, 0.34);
      ctx.lineWidth = 1;
      sketchHatch(ctx,x,y,width,height,phase,!!motion);
      if (motion) {
        ctx.strokeStyle = rgba(color, 0.65);
        ctx.lineWidth = 1.2;
        ctx.beginPath();
        const penY = y + ((motion.time * 22 + seed * 13) % Math.max(height, 1));
        ctx.moveTo(x, penY); ctx.lineTo(x + width, penY - 2); ctx.stroke();
      }
    } else if (styleId === 'resonance') {
      const glass = ctx.createLinearGradient(x, 0, x + width, 0);
      const rim = color.map(v => Math.round(120 + v * 0.5));
      glass.addColorStop(0, rgba(color, 0.88));
      glass.addColorStop(0.065, rgba(rim, 0.86));
      glass.addColorStop(0.15, rgba(color, 0.56));
      glass.addColorStop(0.63, rgba(color, 0.32));
      glass.addColorStop(0.92, rgba(color, 0.64));
      glass.addColorStop(1, rgba(color, 0.8));
      ctx.shadowBlur = 4 + velocity * 5;
      ctx.shadowColor = rgba(color, 0.45);
      ctx.fillStyle = glass;
      ctx.fill();
      ctx.shadowBlur = 0;
      ctx.clip();
      const bevel = ctx.createLinearGradient(0, y, 0, y + height);
      bevel.addColorStop(0, '#ffffff90');
      bevel.addColorStop(Math.min(0.42, 1.8 * radius / height), '#ffffff00');
      bevel.addColorStop(Math.max(0.58, 1 - 2.4 * radius / height), '#ffffff00');
      bevel.addColorStop(1, rgba(color, 0.8));
      ctx.fillStyle = bevel;
      ctx.fillRect(x, y, width, height);
      ctx.lineWidth = Math.min(3, 1.1 + width * 0.04);
      ctx.strokeStyle = rgba(rim, 0.84);
      ctx.stroke();
      ctx.fillStyle = '#ffffff28';
      ctx.beginPath();
      ctx.moveTo(x, y);
      ctx.lineTo(x + width, y);
      ctx.lineTo(x + width, y + Math.min(height * 0.2, width * 0.6));
      ctx.quadraticCurveTo(x + width * 0.43, y + radius, x, y + Math.min(height * 0.5, width));
      ctx.fill();
    } else {
      if (active) {
        ctx.shadowColor = rgba(color, 0.7);
        ctx.shadowBlur = 14;
      }
      const gloss = ctx.createLinearGradient(x, 0, x + width, 0);
      gloss.addColorStop(0, rgba(color, 0.45 + velocity * 0.4));
      gloss.addColorStop(0.16, rgba(color, 0.6 + velocity * 0.4));
      gloss.addColorStop(0.83, rgba(color, 0.39 + velocity * 0.45));
      gloss.addColorStop(1, rgba(color, 0.31 + velocity * 0.4));
      ctx.fillStyle = gloss;
      ctx.fill();
      ctx.shadowBlur = 0;
      const sheen = ctx.createLinearGradient(x, y, x, y + height);
      sheen.addColorStop(0, '#ffffff92');
      sheen.addColorStop(Math.min(0.4, radius * 1.4 / height), '#ffffff0d');
      sheen.addColorStop(Math.max(0.6, 1 - radius * 2 / height), '#10092300');
      sheen.addColorStop(1, '#10092352');
      ctx.fillStyle = sheen;
      ctx.fill();
      ctx.strokeStyle = rgba(color, active ? 1 : 0.6);
      ctx.lineWidth = Math.min(2.2, 0.7 + width * 0.02);
      ctx.stroke();
    }
    ctx.restore();
  }

  function lumenKeyboardPreview(ctx, width, y, height, count, keys) {
    const w = width / count;
    const layout = {};
    for (let i = 0; i < count; i++) {
      layout[i] = {x:i*w, width:w};
      lumenKey(ctx, i*w, y, w, height, false, keys[i] ? 1 : 0, keys[i], 1, i);
    }
    for (let i = 1; i < count; i++) {
      if (![0,3].includes(i % 7)) lumenKey(ctx, (i-0.29)*w, y, w*0.58, 0.67*height, true, 0, null, 1, i);
    }
    lumenLights(ctx, width, y, 1, {keys, strikes:[]}, true, false, layout);
  }

  function preview(canvas, id, settings = {}) {
    const ctx = canvas.getContext('2d');
    const theme = styles[id];
    const width = 320, height = 140, keyY = id === 'lumen' ? 98 : 111;
    canvas.width = width * 2; canvas.height = height * 2;
    ctx.scale(2, 2);
    const bg = ctx.createLinearGradient(0, 0, 0, height);
    theme.background.forEach((color, i) => bg.addColorStop(i / 2, color));
    if (theme.reactive) ctx.drawImage(backdrop(id, width, keyY, bg), 0, 0);
    else { ctx.fillStyle = bg; ctx.fillRect(0, 0, width, height); }
    if (id === 'lumen') {
      const colors = settings.hand_color_mode === 'tracks' ? theme.colors :
        [parseHex(settings.hand_left_color) || [56,189,248], parseHex(settings.hand_right_color) || [244,114,182]];
      lumenSky(ctx, width, keyY, 1, {energy:0.5, bass:0.4}, true);
      const keys = {};
      for (const [i, y, bottom, c] of [[2,-8,29,0],[4,32,keyY,0],[6,8,43,0],[9,18,58,1],[11,54,keyY,1],[12,-8,30,1],[14,36,55,1]]) {
        const active = bottom === keyY;
        if (active) keys[i] = {col:colors[c], alpha:1, velocity:0.9, age:0.12, release:0};
        note(ctx, id, i*20+1, y, 18, bottom-y, colors[c], 0.9, active, i, {time:1, playheadY:keyY, rising:settings.direction==='rising', midi:i});
      }
      lumenKeyboardPreview(ctx, width, keyY, height-keyY, 16, keys);
      return;
    }
    const colors = theme.reactive ? [[56,189,248], [244,114,182]] : theme.colors;
    if (id === 'resonance') {
      atmosphere(ctx, width, keyY, 1.2, 0.8, 0.55, true, [], colors);
    } else if (id === 'supernova') {
      eclipse(ctx, width, keyY, 1, 0.66, 0.35, null);
    } else if (id === 'symphony') {
      manuscript(ctx, width, keyY, 0.4, 1, true);
      const phrase = [52, 60, 64, 55, 67, 71, 60, 48, 72, 55, 67, 64, 71, 48, 67, 72]
        .map((midi, i) => ({ midi, start: i * 0.52, end: i * 0.52 + 0.5, velocity: 0.8 }));
      staff(ctx, width, keyY, 1.7, arrangeStaff(phrase, () => null), null, {});
    } else if (theme.paper) paper(ctx, width, height);
    ctx.strokeStyle = theme.grid;
    for (let x = 0; x < width; x += 40) { ctx.beginPath(); ctx.moveTo(x, 0); ctx.lineTo(x, keyY); ctx.stroke(); }
    const samples = theme.reactive
      ? [[24,5,46,0], [64,47,69,0], [94,-9,42,0], [124,23,34,1], [154,66,50,1], [174,8,35,1], [284,55,22,1]]
      : [[34,14,35,0], [75,48,66,1], [115,-9,40,2], [155,24,40,0], [195,73,43,2], [235,5,52,1], [275,57,30,3]];
    samples.forEach(([x,y,h,c], i) => {
      if (id === 'resonance' && y + h >= keyY) resonance(ctx, x + 6, keyY, 12, keyY, {col:colors[c],alpha:1,velocity:0.9,age:0.12}, 0.8, 0.5);
      note(ctx, id, x, y, 13, h, colors[c], 0.85, y + h >= keyY, i, id === 'resonance' ? {playheadY:keyY} : null);
      if (theme.reactive && y + h >= keyY) strike(ctx, id, x + 6, keyY, 10, colors[c], 0.8, id === 'resonance' ? 0.19 : 0.08, 60, i, true);
    });
    for (let i = 0; i < 16; i++) {
      ctx.fillStyle = theme.white[1]; ctx.fillRect(i * 20, keyY, 19, 29);
      if (theme.reactive && (i === 3 || i === 7)) {
        keyLight(ctx, id, i * 20, keyY, 19, 29, {col: colors[i === 3 ? 0 : 1], alpha: 1, velocity: 0.88, age: 0.08}, false);
      }
      const n = theme.reactive ? i - 1 : i;
      if ([0,1,3,4,5].includes(n % 7)) { ctx.fillStyle = theme.black[1]; ctx.fillRect(n * 20 + 14, keyY, 11, 17); }
    }
    ctx.fillStyle = theme.accent; ctx.fillRect(0, keyY, width, 2);
  }

  window.PianoStyles = { styles, normalize, normalizeBackground, keyboardStyles, normalizeKeyboard, effectiveKeyboard, noteStyles, normalizeNoteStyle, effectiveNoteStyle, sheetStyles, normalizeSheetStyle, effectiveSheetStyle, keyColor, keyboard, keyboardDetail, keyboardPreview, note, paper, backdrop, eclipse, manuscript, arrangeStaff, staff, glow, atmosphere, resonance, strike, keyLight, lumenKey, lumenLights, lumenSky, preview };
})();
