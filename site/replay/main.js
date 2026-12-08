// The replay page: plays the round of the link, with sound, and can save it as a video.
//
// Two kinds of links (pages.js): the small QR code holds the events of a round, which are acted
// out again (director.js); the big QR codes hold the recorded moves, with which the game itself
// plays the round again (film.js). A recording has several pages: the first one opens this
// page, the others are scanned here (scan.js) or one after the other with the phone's camera
// app (they are kept in localStorage until the recording is complete).

import { JINGLES } from './data.gen.js';
import { W, H } from './lcd.js';
import { decode, Replay, TOTAL } from './director.js';
import { parseLink, Pages, decodeRecording } from './pages.js';
import { makeFilm, FilmPlayer } from './film.js';
import { startScanner } from './scan.js';

const DEMO = '17202D161T343K3X4C5G5U7V7W939DAHALBKCHEEFOGFGUHXIQIRJHLDL7MGNROPQ7Q2RPSSUTVWW1XXXUYCYR00000000';
const SCALE = 4;
const DT = 1 / 30;
const PAPER = [183, 196, 178];
const INK = [24, 30, 24];
const LED = { green: '#35c759', orange: '#ff9f0a', red: '#ff453a', off: '#555' };

const $ = (id) => document.getElementById(id);
const canvas = $('lcd');
const ctx = canvas.getContext('2d');
canvas.width = W * SCALE;
canvas.height = H * SCALE;
const small = document.createElement('canvas');
small.width = W;
small.height = H;
const sctx = small.getContext('2d');
const image = sctx.createImageData(W, H);

let store = null;
try {
  store = window.localStorage;
} catch {
  store = null;
}
const pages = new Pages(store);

/** what is played: { kind: 'events', data } or { kind: 'film', film } */
let source = null;
let total = TOTAL;
let replay = null;
let playing = false;
let last = 0;
let acc = 0;
let audio = null;
let recorder = null;
let stopCamera = null;

// ---------------------------------------------------------------- sound
// Events: the game's jingles, one at a time like the game's sound thread (the newest request
// waits for the end of the running one). Film: the tones as the program played them.
const sound = {
  until: 0,
  pending: 0,
  timer: 0,
  on: true,
  ensure() {
    if (!audio) {
      const AC = window.AudioContext || window.webkitAudioContext;
      if (!AC) return null;
      audio = new AC();
      audio.master = audio.createGain();
      audio.master.connect(audio.destination);
      audio.tape = audio.createMediaStreamDestination ? audio.createMediaStreamDestination() : null;
      if (audio.tape) audio.master.connect(audio.tape);
    }
    if (audio.state === 'suspended') audio.resume();
    return audio;
  },
  get muted() {
    return !audio || (!this.on && !recorder);
  },
  request(n) {
    if (this.muted) return;
    const now = audio.currentTime;
    if (now >= this.until) this.start(n, now);
    else {
      this.pending = n;
      clearTimeout(this.timer);
      this.timer = setTimeout(() => {
        const p = this.pending;
        this.pending = 0;
        if (p && playing) this.start(p, Math.max(audio.currentTime, this.until));
      }, (this.until - now) * 1000);
    }
  },
  start(n, at) {
    let t = at + 0.01;
    for (const [freq, seconds, volume] of JINGLES[n] || []) {
      this.beep(freq, seconds, volume, t);
      t += seconds;
    }
    this.until = t;
  },
  tone(freq, seconds, volume) {
    if (!this.muted && freq > 0 && seconds > 0) this.beep(freq, seconds, volume, audio.currentTime + 0.01);
  },
  beep(freq, seconds, volume, t) {
    const osc = audio.createOscillator();
    const gain = audio.createGain();
    osc.type = 'square';
    osc.frequency.value = freq;
    gain.gain.value = 0.1 * (volume / 100);
    osc.connect(gain).connect(audio.master);
    osc.start(t);
    osc.stop(t + Math.max(seconds - 0.004, 0.01));
  },
  stop() {
    clearTimeout(this.timer);
    this.pending = 0;
    this.until = 0;
  },
};

// ---------------------------------------------------------------- picture
function show() {
  replay.draw();
  const px = image.data;
  const lcd = replay.lcd;
  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      const c = lcd.get(x, y) ? INK : PAPER;
      const i = 4 * (y * W + x);
      px[i] = c[0];
      px[i + 1] = c[1];
      px[i + 2] = c[2];
      px[i + 3] = 255;
    }
  }
  sctx.putImageData(image, 0, 0);
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(small, 0, 0, canvas.width, canvas.height);
  $('bar').value = String(Math.min(replay.t, total));
  $('frame').style.setProperty('--led', LED[replay.led] || LED.off);
}

function newReplay() {
  sound.stop();
  replay =
    source.kind === 'film'
      ? new FilmPlayer(source.film, (f, s, v) => {
          if (playing) sound.tone(f, s, v);
        })
      : new Replay(source.data, (n) => {
          if (playing) sound.request(n);
        });
}

function seek(t) {
  const was = playing;
  playing = false;
  newReplay();
  while (replay.t < t - DT / 2 && !replay.done) replay.step(DT);
  playing = was;
  acc = 0;
  show();
}

function setPlaying(on) {
  playing = on;
  $('play').textContent = on ? '暫停' : replay && replay.done ? '重播' : '播放';
  if (on) {
    sound.ensure();
    last = performance.now();
    requestAnimationFrame(tick);
  } else sound.stop();
}

function tick(now) {
  if (!playing) return;
  acc += Math.min((now - last) / 1000, 0.25);
  last = now;
  let moved = false;
  while (acc >= DT && !replay.done) {
    replay.step(DT);
    acc -= DT;
    moved = true;
  }
  if (moved) show();
  if (replay.done) {
    setPlaying(false);
    if (recorder) finishRecording();
    return;
  }
  requestAnimationFrame(tick);
}

// ---------------------------------------------------------------- video
function videoType() {
  if (!window.MediaRecorder || !canvas.captureStream) return null;
  const types = ['video/mp4;codecs=avc1.42E01E,mp4a.40.2', 'video/mp4', 'video/webm;codecs=vp9,opus', 'video/webm;codecs=vp8,opus', 'video/webm'];
  return types.find((t) => MediaRecorder.isTypeSupported(t)) || null;
}

function startRecording() {
  const type = videoType();
  if (!type) {
    $('video').textContent = '這個瀏覽器不能直接存影片，請改用手機內建的螢幕錄影。';
    return;
  }
  sound.ensure();
  const stream = canvas.captureStream(30);
  if (audio && audio.tape) for (const track of audio.tape.stream.getAudioTracks()) stream.addTrack(track);
  const chunks = [];
  recorder = new MediaRecorder(stream, { mimeType: type, videoBitsPerSecond: 2500000 });
  recorder.ondataavailable = (e) => e.data.size && chunks.push(e.data);
  recorder.onstop = () => {
    const ext = type.startsWith('video/mp4') ? 'mp4' : 'webm';
    const blob = new Blob(chunks, { type: type.split(';')[0] });
    const what = source.kind === 'film' ? 'replay' : `${source.data.scores[0]}-${source.data.scores[1]}`;
    const name = `fish-duel-dx-${what}.${ext}`;
    const url = URL.createObjectURL(blob);
    const box = $('video');
    box.textContent = '';
    const a = document.createElement('a');
    a.href = url;
    a.download = name;
    a.className = 'button';
    a.textContent = `下載影片（${(blob.size / 1048576).toFixed(1)} MB）`;
    box.append(a);
    const file = new File([blob], name, { type: blob.type });
    if (navigator.canShare && navigator.canShare({ files: [file] })) {
      const b = document.createElement('button');
      b.textContent = '分享';
      b.onclick = () => navigator.share({ files: [file], title: '釣魚對決 DX 回放' }).catch(() => {});
      box.append(b);
    }
    recorder = null;
    $('record').disabled = false;
    window.__video = { size: blob.size, type: blob.type };
  };
  $('record').disabled = true;
  $('video').textContent = `錄製中，要播完整段（約 ${Math.round(total)} 秒），請讓這個畫面開著…`;
  seek(0);
  recorder.start(1000);
  setPlaying(true);
}

function finishRecording() {
  // a little longer so the last picture and tone are on the film
  setTimeout(() => recorder && recorder.state !== 'inactive' && recorder.stop(), 600);
}

// ---------------------------------------------------------------- page
function scene(name) {
  for (const id of ['player', 'more', 'busy', 'empty']) $(id).hidden = id !== name;
  if (name !== 'more') closeCamera();
  if (name !== 'player' && playing) setPlaying(false);
}

function openPlayer(summary) {
  scene('player');
  $('summary').textContent = summary;
  $('note-events').hidden = source.kind !== 'events';
  $('note-film').hidden = source.kind !== 'film';
  $('bar').max = String(total);
  $('video').textContent = '';
  setPlaying(false);
  seek(0);
  $('play').textContent = '播放';
}

function empty(why = '') {
  scene('empty');
  $('why').textContent = why;
}

function playEvents(text) {
  const d = decode(text);
  if (d.error) return empty('這個連結不完整或已經損壞，請重新掃描主機上的 QR code。');
  source = { kind: 'events', data: d };
  total = TOTAL;
  const fish = [0, 0];
  for (const e of d.events) if (e.kind <= 3) fish[e.p] += 1;
  const who = d.scores[0] > d.scores[1] ? 'P1 獲勝' : d.scores[1] > d.scores[0] ? 'P2 獲勝' : '平手';
  return openPlayer(`${who}　P1 ${d.scores[0]} 分（${fish[0]} 條）　P2 ${d.scores[1]} 分（${fish[1]} 條）`);
}

/** Some pages of a recording are still missing. */
function needMore(message = '') {
  scene('more');
  const have = pages.got.map((p, i) => (p ? i + 1 : 0)).filter(Boolean);
  $('more-have').textContent = `這一局的完整回放有 ${pages.pages} 張 QR code，已經讀到第 ${have.join('、')} 張。`;
  $('more-next').textContent = `請在主機上按中鍵換到第 ${pages.missing + 1} 張（螢幕右上角會顯示 ${pages.missing + 1}/${pages.pages}），再掃描它。`;
  $('more-status').textContent = message;
  $('dots').textContent = Array.from({ length: pages.pages }, (_, i) => (pages.got[i] ? '●' : '○')).join(' ');
}

async function openCamera() {
  if (stopCamera) return;
  $('camera').disabled = true;
  try {
    stopCamera = await startScanner($('view'), scanned);
    $('view').hidden = false;
    $('more-status').textContent = '把相機對準主機螢幕上的 QR code，靠近到它佔畫面的大半。';
  } catch {
    $('camera').disabled = false;
    $('more-status').textContent = '打不開相機（沒有相機或沒有允許使用）。也可以直接用手機的相機 App 一張一張掃，每掃一張會回到這一頁。';
  }
}

function closeCamera() {
  if (stopCamera) stopCamera();
  stopCamera = null;
  $('view').hidden = true;
  $('camera').disabled = false;
}

/** A QR code was read by the camera here. */
function scanned(text) {
  const link = parseLink(text);
  if (link.kind !== 'page') return;
  const result = pages.add(link);
  if (result === 'again') {
    if (!pages.complete) $('more-status').textContent = `第 ${link.page + 1} 張已經讀過了，請在主機上按中鍵換到第 ${pages.missing + 1} 張。`;
    return;
  }
  if (navigator.vibrate) navigator.vibrate(80);
  if (pages.complete) buildFilm();
  else needMore(result === 'other' ? '這是另一局的 QR code，改讀這一局。' : `讀到第 ${link.page + 1} 張了。`);
}

async function buildFilm() {
  scene('busy');
  const rec = decodeRecording(pages.words());
  if (rec.error) {
    pages.forget();
    return empty('QR code 裡的紀錄讀不出來，請回到主機重新掃描。');
  }
  const made = await makeFilm(rec);
  if (made.error === 'program') return empty(`網站上沒有這個版本的遊戲程式（編號 ${rec.program}），所以沒辦法重播。請用最新的程式再玩一局。`);
  if (made.error) return empty(`重播的時候出錯了：${made.detail || ''}`);
  source = { kind: 'film', film: made.film, recording: rec };
  total = made.film.total;
  const size = `${pages.pages} 張 QR code，${Math.ceil((rec.numbers * 10) / 8)} bytes`;
  return openPlayer(made.film.faithful ? `完整回放（${size}）` : `完整回放（${size}）。注意：重播的結果和主機上的不一樣，這段影片可能和實際的比賽有出入。`);
}

function load() {
  const link = parseLink(location.hash);
  $('demo').href = '#' + DEMO;
  if (link.kind === 'events') return playEvents(link.text);
  if (link.kind === 'page') {
    pages.add(link);
    return pages.complete ? buildFilm() : needMore();
  }
  if (link.kind === 'bad') return empty('這個連結不完整或已經損壞，請重新掃描主機上的 QR code。');
  if (pages.count > 0 && !pages.complete) return needMore();
  return empty();
}

async function fullDemo(e) {
  e.preventDefault();
  scene('busy');
  try {
    const round = await (await fetch(new URL('testdata/round.json', import.meta.url))).json();
    pages.forget();
    for (const text of round.pages) pages.add(parseLink(text), false);
    await buildFilm();
  } catch {
    empty('示範回放載入失敗。');
  }
}

$('play').onclick = () => {
  if (replay.done) seek(0);
  setPlaying(!playing);
};
$('bar').oninput = (e) => {
  if (recorder) return;
  seek(Number(e.target.value));
};
$('sound').onchange = (e) => {
  sound.on = e.target.checked;
  if (!sound.on) sound.stop();
};
$('record').onclick = startRecording;
$('camera').onclick = openCamera;
$('restart').onclick = () => {
  pages.forget();
  history.replaceState(null, '', location.pathname);
  empty();
};
$('demo-full').onclick = fullDemo;
window.addEventListener('hashchange', load);
// for tests: the state, a way to jump, and "the camera saw this text"
window.__replay = {
  get replay() {
    return replay;
  },
  get source() {
    return source;
  },
  get total() {
    return total;
  },
  pages,
  seek,
  scanned,
  TOTAL,
};
load();
