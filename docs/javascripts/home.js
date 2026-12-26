/*
 * SPDX-FileCopyrightText: 2026 Arne K.
 * SPDX-License-Identifier: EUPL-1.2
 *
 * The first page: a small WebGL 2 scene with the window of usrfm in parts, and the pictures
 * that can be turned around. No libraries. Without WebGL or with reduced motion the page
 * keeps its still pictures.
 */
(() => {
  "use strict";

  const root = document.documentElement;
  const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
  const mix = (a, b, t) => a + (b - a) * t;
  const smooth = (x) => x * x * (3 - 2 * x);
  const out = (x) => 1 - (1 - x) ** 4;

  // ---------------------------------------------------------------- the scene

  // Everything is measured in pixels of the real window, which is 1156 x 756.
  const W = 1156;
  const H = 756;
  // The file under the window. .closed in home.css has the same numbers.
  const FILE = { w: W + 128, h: H + 128, cell: 32 };

  // rect: x, y, width, height in the window. z: height when open. dx, dy: where it moves to.
  const PARTS = [
    { rect: [0, 0, W, H], r: 14, t: 14, z: 110, picture: "plate" },
    { rect: [6, 53, 219, 697], r: 9, t: 8, z: 250, dx: -40, picture: "plain" },
    { rect: [229, 53, 597, 655], r: 9, t: 8, z: 214, picture: "plain" },
    { rect: [229, 708, 918, 39], r: 9, t: 8, z: 214, dy: 34, picture: "plain" },
    { rect: [826, 53, 321, 655], r: 9, t: 8, z: 292, dx: 46, picture: "plain" },
    { rect: [493, 108, 308, 537], r: 10, t: 8, z: 452, dx: 4, dy: -4, picture: "part-menu" },
  ];
  const WIDTHS = { plate: [1156, 2312], plain: [1156, 2312], "part-menu": [308, 616] };

  const COLORS = {
    dark: { side: [0.12, 0.12, 0.12], edge: [0.4, 0.42, 0.4], shade: 0.6, ground: 0.6, fold: [0.91, 0.91, 0.91] },
    light: { side: [0.74, 0.75, 0.74], edge: [1, 1, 1], shade: 0.32, ground: 0.2, fold: [0.04, 0.48, 0.21] },
  };
  const GREEN = [0x3f / 255, 0xd1 / 255, 0x5f / 255];

  const VERTEX = `#version 300 es
  layout(location=0) in vec3 aPos; layout(location=1) in vec3 aNormal; layout(location=2) in vec2 aUv;
  uniform mat3 uTurn; uniform vec3 uMove, uGrow, uPlace; uniform vec2 uView;
  out vec3 vPos, vNormal; out vec2 vUv; out float vFace;
  const float FAR = 3400.;
  void main() {
    vec3 p = aPos * uGrow + uMove;
    vec3 w = uTurn * p * uPlace.z;
    vPos = p; vNormal = aNormal; vUv = aUv; vFace = step(.99, aNormal.z);
    float d = (FAR - w.z) / FAR;
    // The middle of the window stays at its place on the screen, whatever the depth is.
    gl_Position = vec4((w.xy + uPlace.xy * d) * 2. / uView, -w.z / 6000. * d, d);
  }`;

  const FRAGMENT = `#version 300 es
  precision highp float;
  in vec3 vPos, vNormal; in vec2 vUv; in float vFace;
  uniform mat3 uTurn; uniform sampler2D uTexture; uniform vec3 uColor, uSide, uEdge, uLight;
  uniform vec4 uBox[7], uHeight[7]; uniform vec2 uHand;
  uniform float uHasTexture, uShade, uShimmer, uGlow, uSheen, uGround;
  out vec4 color;
  float box(vec2 p, vec2 b, float r) { vec2 q = abs(p) - b + r; return min(max(q.x, q.y), 0.) + length(max(q, 0.)) - r; }
  void main() {
    vec3 n = normalize(uTurn * vNormal);
    // 1 for a face that looks at the viewer, so a closed window has the colors of the picture.
    float light = clamp(1. + (dot(n, uLight) - uLight.z) * .5, .3, 1.3);
    vec3 toLight = transpose(uTurn) * uLight; vec2 slope = toLight.xy / max(toLight.z, .4);
    float lit = 1.;
    for (int i = 0; i < 7; i++) {
      float up = uHeight[i].x - vPos.z;
      if (up < .5 || uHeight[i].z <= 0.) continue;
      float soft = 4. + up * .4;
      float s = 1. - smoothstep(-soft, soft, box(vPos.xy + slope * up - uBox[i].xy, uBox[i].zw, uHeight[i].y));
      lit *= 1. - s * uHeight[i].z * uShade / (1. + up * .002);
    }
    if (uGround > 0.) { color = vec4(0., 0., 0., (1. - lit) * uGround); return; }
    vec3 c = mix(uSide, uEdge, step(.3, vNormal.z));
    if (vFace > .5) c = uHasTexture > .5 ? texture(uTexture, vUv).rgb : uColor;
    c *= light * lit;
    // The light that runs over the surface once: a wide band and a thin one behind it.
    float along = dot(vPos.xy, vec2(.83, .56));
    float band = exp(-pow((along - uShimmer) / 150., 2.)) + .5 * exp(-pow((along - uShimmer + 320.) / 40., 2.));
    c += band * uGlow * (vFace > .5 ? .17 : .7);
    // A faint reflection that follows the pointer.
    vec2 hand = vPos.xy - uHand;
    c += uSheen * exp(-dot(hand, hand) / 150000.) * (vFace > .5 ? .05 : .3);
    color = vec4(c, 1.);
  }`;

  /** A plate with a small bevel. The outline runs counterclockwise, and every corner of it
   *  can be seen from the middle. */
  function plate(outline, t, bevel, uv) {
    const v = [];
    const n = outline.length;
    const side = ([ax, ay], [bx, by]) => {
      const l = Math.hypot(bx - ax, by - ay) || 1;
      return [(by - ay) / l, (ax - bx) / l];
    };
    // Moves every edge inward. This also works for corners that point inward.
    const inner = outline.map((point, i) => {
      const a = side(outline[(i + n - 1) % n], point);
      const b = side(point, outline[(i + 1) % n]);
      const k = bevel / (1 + a[0] * b[0] + a[1] * b[1]);
      return [point[0] - (a[0] + b[0]) * k, point[1] - (a[1] + b[1]) * k];
    });
    const add = ([x, y], z, nx, ny, nz) => v.push(x, y, z, nx, ny, nz, ...uv(x, y));
    const quad = (a, b, c, d, ka, kb, z0, z1, nz) => {
      const f = Math.hypot(1, nz);
      const one = (p, k, z) => add(p, z, k[0] / f, k[1] / f, nz / f);
      one(a, ka, z0); one(b, kb, z0); one(d, kb, z1);
      one(a, ka, z0); one(d, kb, z1); one(c, ka, z1);
    };
    for (let i = 0; i < n; i++) {
      const j = (i + 1) % n;
      const [a, b] = [outline[i], outline[j]];
      const own = side(a, b);
      // Round corners are many short edges and share the direction of their light.
      const short = Math.hypot(b[0] - a[0], b[1] - a[1]) < 6;
      const share = (p, q, r) => {
        const [x, y] = [side(p, q), side(q, r)];
        const l = Math.hypot(x[0] + y[0], x[1] + y[1]);
        return [(x[0] + y[0]) / l, (x[1] + y[1]) / l];
      };
      const ka = short ? share(outline[(i + n - 1) % n], a, b) : own;
      const kb = short ? share(a, b, outline[(j + 1) % n]) : own;
      add([0, 0], t, 0, 0, 1); add(inner[i], t, 0, 0, 1); add(inner[j], t, 0, 0, 1);
      quad(a, b, inner[i], inner[j], ka, kb, t - bevel, t, 1);
      quad(a, b, a, b, ka, kb, 0, t - bevel, 0);
    }
    return new Float32Array(v);
  }

  function rounded(w, h, r) {
    const middles = [[w / 2 - r, h / 2 - r], [r - w / 2, h / 2 - r], [r - w / 2, r - h / 2], [w / 2 - r, r - h / 2]];
    return middles.flatMap(([x, y], quarter) => Array.from({ length: 7 }, (_, i) => {
      const angle = (quarter + i / 6) * Math.PI / 2;
      return [x + Math.cos(angle) * r, y + Math.sin(angle) * r];
    }));
  }

  /** Loads a picture in the first format the browser knows. */
  function loadPicture(folder, name, theme, large) {
    const picture = document.createElement("picture");
    for (const end of ["jxl", "avif", "webp"]) {
      const source = document.createElement("source");
      source.type = `image/${end}`;
      source.srcset = `${folder}${name}-${theme}-${WIDTHS[name][large ? 1 : 0]}.${end}`;
      picture.append(source);
    }
    const image = new Image();
    picture.append(image);
    return new Promise((done, fail) => {
      image.onload = () => done(image);
      image.onerror = fail;
      image.src = `${folder}${name}-${theme}-${WIDTHS[name][0]}.png`;
    });
  }

  function startScene(hero) {
    const canvas = hero.querySelector("canvas");
    const still = hero.querySelector(".closed");
    const gl = canvas.getContext("webgl2", { antialias: true, alpha: true });
    if (!gl) return false;

    const program = gl.createProgram();
    for (const [type, source] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]]) {
      const shader = gl.createShader(type);
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return false;
    gl.useProgram(program);
    const u = {};
    for (let i = 0; i < gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS); i++) {
      const { name } = gl.getActiveUniform(program, i);
      u[name.replace("[0]", "")] = gl.getUniformLocation(program, name);
    }

    const mesh = (data) => {
      const array = gl.createVertexArray();
      gl.bindVertexArray(array);
      gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
      gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
      for (const [at, size, offset] of [[0, 3, 0], [1, 3, 12], [2, 2, 24]]) {
        gl.enableVertexAttribArray(at);
        gl.vertexAttribPointer(at, size, gl.FLOAT, false, 32, offset);
      }
      return { array, count: data.length / 8 };
    };

    for (const part of PARTS) {
      const [x, y, w, h] = part.rect;
      const uv = part.picture === "part-menu"
        ? (px, py) => [px / w + 0.5, 0.5 - py / h]
        : (px, py) => [(x + w / 2 + px) / W, (y + h / 2 - py) / H];
      part.mesh = mesh(plate(rounded(w, h, part.r), part.t, 1.4, uv));
      part.center = [x + w / 2 - W / 2, H / 2 - y - h / 2];
    }
    // The file has the shape of the green one in the logo, with its cut and folded corner.
    const none = () => [0, 0];
    const [fw, fh, c] = [FILE.w / 2, FILE.h / 2, FILE.cell];
    const file = mesh(plate([[-fw, -fh], [fw, -fh], [fw, fh - 2 * c], [fw - 2 * c, fh - 2 * c], [fw - 2 * c, fh], [-fw, fh]], 26, 2.4, none));
    const fold = mesh(plate([[-c, -c], [c, -c], [c, 0], [0, 0], [0, c], [-c, c]], 26, 2.4, none));
    const ground = mesh(new Float32Array([[-1, -1], [1, -1], [1, 1], [-1, -1], [1, 1], [-1, 1]].flatMap(([x, y]) => [x * 1700, y * 1500, 0, 0, 0, 1, 0, 0])));

    const sharp = gl.getExtension("EXT_texture_filter_anisotropic");
    const known = {};
    const pictures = (theme) => known[theme] ??= (async () => {
      const large = canvas.clientWidth * Math.min(devicePixelRatio, 2) > 1100;
      const names = Object.keys(WIDTHS);
      const images = await Promise.all(names.map((name) => loadPicture(hero.dataset.pictures, name, theme, large)));
      return Object.fromEntries(images.map((image, i) => {
        const texture = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D, texture);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image);
        gl.generateMipmap(gl.TEXTURE_2D);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
        if (sharp) gl.texParameterf(gl.TEXTURE_2D, sharp.TEXTURE_MAX_ANISOTROPY_EXT, 8);
        return [names[i], texture];
      }));
    })();

    // State

    let shown = null;
    let theme = "dark";
    let size = [1, 1];
    let header = 0;
    let below = 0;
    let goal = 0;
    let scroll = 0;
    let born = 0;
    let shimmer = -1;
    let shone = "";
    let frame = 0;
    let before = 0;
    let visible = true;
    const hand = { x: 0, y: 0, gx: 0, gy: 0 };

    const wake = () => {
      if (!frame && visible && shown) frame = requestAnimationFrame(draw);
    };
    const read = () => {
      const run = hero.offsetHeight - size[1];
      goal = run > 0 ? clamp(window.scrollY / run / 0.9) : 0;
      wake();
    };
    const measure = () => {
      const { clientWidth: w, clientHeight: h } = canvas;
      const scale = Math.min(devicePixelRatio || 1, 2);
      size = [w, h];
      canvas.width = Math.round(w * scale);
      canvas.height = Math.round(h * scale);
      header = document.querySelector(".md-header")?.offsetHeight ?? 0;
      hero.style.setProperty("--head", `${header}px`);
      // On narrow screens the scene has the room under the text.
      const text = hero.querySelector(".intro");
      below = text.offsetTop + text.offsetHeight;
      read();
    };

    /** Around the long axis of the screen after around the middle of the window, by columns. */
    const turn = (ax, az) => {
      const [cx, sx, cz, sz] = [Math.cos(ax), Math.sin(ax), Math.cos(az), Math.sin(az)];
      return [cz, cx * sz, sx * sz, -sz, cx * cz, sx * cz, 0, -sx, cx];
    };

    function draw(now) {
      frame = 0;
      const step = Math.min(50, now - before);
      before = now;
      born ||= now;
      const follow = 1 - Math.exp(-step / 85);
      scroll += (goal - scroll) * follow;
      if (Math.abs(goal - scroll) < 0.0003) scroll = goal;
      hand.x += (hand.gx - hand.x) * follow * 0.5;
      hand.y += (hand.gy - hand.y) * follow * 0.5;

      const age = (now - born) / 1900;
      const enter = out(clamp(age));
      const close = smooth(clamp(scroll));
      const open = 1 - close;

      // Where the window is on the screen, open and closed.
      const [w, h] = size;
      const wide = w >= 900;
      const s1 = Math.min(960 / W, w * 0.84 / FILE.w, (h - header) * 0.6 / H);
      const s0 = wide ? Math.min(w * 0.42 / W, h * 0.74 / H, 1) : Math.min(w * 0.72 / W, Math.max(h - below, 170) / 760);
      const s = mix(s0 * mix(0.92, 1, enter), s1, close);
      const x = wide ? mix(w * 0.205, 0, close) : 0;
      const y = mix(wide ? -h * 0.1 : h / 2 - below - Math.max(h - below, 170) * 0.6, -header / 2, close);
      const lean = open * mix(0.55, 1, enter);
      const turned = turn(lean * (-0.94 + hand.y * 0.08), lean * (0.56 + hand.x * 0.12));

      const colors = COLORS[theme];
      gl.viewport(0, 0, canvas.width, canvas.height);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      gl.enable(gl.DEPTH_TEST);
      gl.uniformMatrix3fv(u.uTurn, false, turned);
      gl.uniform3f(u.uPlace, x, y, s);
      gl.uniform2f(u.uView, w, h);
      gl.uniform3f(u.uLight, -0.389, 0.463, 0.797);
      gl.uniform1f(u.uShade, colors.shade);
      gl.uniform2f(u.uHand, hand.x * 700, -hand.y * 460);
      gl.uniform1f(u.uSheen, open * enter);

      // The light runs once when the parts have arrived, and once when the window has closed.
      if (!shone && age > 0.6) { shimmer = 0; shone = "open"; }
      if (shone === "open" && shimmer < 0 && scroll > 0.9) { shimmer = 0; shone = "closed"; }
      if (shone === "closed" && scroll < 0.4) shone = "open";
      if (shimmer >= 0) shimmer = shimmer + step / 1500 > 1 ? -1 : shimmer + step / 1500;
      const run = Math.max(shimmer, 0);
      gl.uniform1f(u.uShimmer, mix(-1150, 1400, smooth(run)));
      gl.uniform1f(u.uGlow, shimmer < 0 ? 0 : Math.sin(run * Math.PI));

      const boxes = new Float32Array(28);
      const heights = new Float32Array(28);
      const placed = PARTS.map((part, i) => {
        // The top parts leave first and arrive last.
        const arrive = out(clamp(age * 1.5 - 0.1 - i * 0.07));
        const lift = smooth(clamp(open * 1.3 - 0.05 * (PARTS.length - i))) * arrive;
        const at = [
          part.center[0] + (part.dx || 0) * lift,
          part.center[1] - (part.dy || 0) * lift,
          mix(0.6 + i * 1.2, part.z, lift),
        ];
        boxes.set([at[0], at[1], part.rect[2] / 2, part.rect[3] / 2], i * 4);
        heights.set([at[2], part.r, i === 0 ? 1 : Math.min(1, lift * 3)], i * 4);
        return [part, at, mix(0.1, 1, lift)];
      });
      boxes.set([0, 0, fw, fh], 24);
      heights.set([-26, 0, open], 24);
      gl.uniform4fv(u.uBox, boxes);
      gl.uniform4fv(u.uHeight, heights);

      const put = (what, at, thick, texture, face) => {
        gl.uniform3f(u.uMove, ...at);
        gl.uniform3f(u.uGrow, 1, 1, thick);
        gl.uniform1f(u.uHasTexture, texture ? 1 : 0);
        if (texture) gl.bindTexture(gl.TEXTURE_2D, texture);
        if (face) gl.uniform3fv(u.uColor, face);
        gl.bindVertexArray(what.array);
        gl.drawArrays(gl.TRIANGLES, 0, what.count);
      };
      const paint = (side, edge) => {
        gl.uniform3fv(u.uSide, side);
        gl.uniform3fv(u.uEdge, edge);
      };
      gl.uniform1f(u.uGround, 0);
      paint(colors.side, colors.edge);
      for (const [part, at, thick] of placed) put(part.mesh, at, thick, shown[part.picture]);
      paint(GREEN.map((v) => v * 0.5), GREEN.map((v) => Math.min(1, v * 1.2 + 0.1)));
      put(file, [0, 0, -26], 1, null, GREEN);
      paint(colors.fold.map((v) => v * 0.6), colors.fold.map((v) => Math.min(1, v * 1.2)));
      put(fold, [fw - c, fh - c, -26], 1, null, colors.fold);
      if (open > 0.02) {
        gl.enable(gl.BLEND);
        gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
        gl.uniform1f(u.uGround, colors.ground * open);
        put(ground, [0, 0, -120], 1, null, GREEN);
        gl.disable(gl.BLEND);
      }

      // The real picture takes over when everything is in place.
      still.style.setProperty("--width", `${W * s1}px`);
      still.classList.toggle("there", scroll > 0.985 && shimmer < 0);
      canvas.style.opacity = clamp(age * 4);

      const busy = age < 1.7 || shimmer >= 0 || scroll !== goal
        || Math.abs(hand.gx - hand.x) + Math.abs(hand.gy - hand.y) > 0.002;
      if (busy) wake();
    }

    const useTheme = async () => {
      const wanted = document.body.dataset.mdColorScheme === "default" ? "light" : "dark";
      const loaded = await pictures(wanted);
      theme = wanted;
      shown = loaded;
      wake();
    };
    const giveUp = () => root.classList.remove("moving");

    new MutationObserver(() => useTheme().catch(giveUp)).observe(document.body, { attributeFilter: ["data-md-color-scheme"] });
    new ResizeObserver(measure).observe(canvas);
    addEventListener("scroll", read, { passive: true });
    hero.addEventListener("pointermove", (event) => {
      hand.gx = clamp(event.clientX / size[0] * 2 - 1, -1, 1);
      hand.gy = clamp(event.clientY / size[1] * 2 - 1, -1, 1);
      wake();
    }, { passive: true });
    hero.addEventListener("pointerleave", () => {
      hand.gx = hand.gy = 0;
      wake();
    });
    new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting;
      wake();
    }).observe(hero);
    canvas.addEventListener("webglcontextlost", giveUp);

    measure();
    useTheme().catch(giveUp);
    return true;
  }

  const hero = document.querySelector(".hero");
  if (root.classList.contains("moving") && !startScene(hero)) root.classList.remove("moving");
  matchMedia("(prefers-reduced-motion: reduce)").addEventListener("change", () => location.reload());

  // ------------------------------------------------ pictures with buttons beside them

  /** Buttons that choose one of several panels, with arrow keys like tabs. */
  function chooser(list, choose) {
    const tabs = [...list.querySelectorAll("[role=tab]")];
    const pick = (ix) => {
      tabs.forEach((tab, i) => {
        tab.setAttribute("aria-selected", i === ix);
        tab.tabIndex = i === ix ? 0 : -1;
      });
      choose(ix);
    };
    tabs.forEach((tab, ix) => tab.addEventListener("click", () => pick(ix)));
    list.addEventListener("keydown", (event) => {
      const now = tabs.indexOf(document.activeElement);
      const next = { ArrowRight: now + 1, ArrowDown: now + 1, ArrowLeft: now - 1, ArrowUp: now - 1, Home: 0, End: -1 }[event.key];
      if (next === undefined) return;
      event.preventDefault();
      const ix = (next + tabs.length) % tabs.length;
      pick(ix);
      tabs[ix].focus();
    });
    pick(0);
  }

  const turner = document.querySelector(".turner");
  const cards = [...turner.querySelectorAll(".card")];
  const button = turner.querySelector(".turn");
  const update = () => cards.forEach((card) => {
    const [is, back] = [card.classList.contains("shown"), card.classList.contains("turned")];
    card.querySelector(".front").inert = !is || back;
    card.querySelector(".back").inert = !is || !back;
    if (is) button.textContent = back ? "Turn it back" : "Turn it around";
  });
  const flip = () => {
    turner.querySelector(".card.shown").classList.toggle("turned");
    update();
  };
  button.addEventListener("click", flip);
  cards.forEach((card) => card.querySelector(".front").addEventListener("click", flip));
  chooser(turner.querySelector("[role=tablist]"), (ix) => {
    cards.forEach((card, i) => {
      card.classList.toggle("shown", i === ix);
      if (i !== ix) card.classList.remove("turned");
    });
    update();
  });
  turner.classList.add("ready");

  const views = document.querySelector(".views");
  const deck = [...views.querySelectorAll(".view")];
  chooser(views.querySelector("[role=tablist]"), (ix) => deck.forEach((view, i) => {
    const place = (i - ix + deck.length) % deck.length;
    view.style.setProperty("--place", place);
    view.classList.toggle("shown", place === 0);
    view.inert = place !== 0;
  }));
  views.classList.add("ready");

  // The light runs once over a picture when it comes into view.
  const seen = new IntersectionObserver((entries) => entries.forEach((entry) => {
    if (!entry.isIntersecting) return;
    entry.target.classList.add("seen");
    seen.unobserve(entry.target);
  }), { threshold: 0.5 });
  document.querySelectorAll(".shine").forEach((picture) => seen.observe(picture));
})();
