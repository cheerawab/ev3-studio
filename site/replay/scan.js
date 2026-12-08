// Reads QR codes with the phone's camera, for the further pages of a full replay.
// Uses the browser's own reader where there is one, otherwise jsQR (vendor/jsQR.js,
// Apache License 2.0).

let jsqr = null;

function loadJsQR() {
  if (!jsqr) {
    jsqr = new Promise((resolve, reject) => {
      const s = document.createElement('script');
      s.src = new URL('vendor/jsQR.js', import.meta.url).href;
      s.onload = () => resolve(window.jsQR);
      s.onerror = () => reject(new Error('jsQR'));
      document.head.append(s);
    });
  }
  return jsqr;
}

/** Text of a QR code in the picture (canvas image data), or ''. */
export function readImage(jsQR, image) {
  const code = jsQR(image.data, image.width, image.height, { inversionAttempts: 'dontInvert' });
  return code ? code.data : '';
}

/**
 * Shows the camera in `video` and calls onText(text) for every QR code seen.
 * Returns a function that stops the camera. Throws when there is no camera or no permission.
 */
export async function startScanner(video, onText) {
  if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) throw new Error('no camera');
  const stream = await navigator.mediaDevices.getUserMedia({ audio: false, video: { facingMode: { ideal: 'environment' }, width: { ideal: 1920 }, height: { ideal: 1080 } } });
  video.srcObject = stream;
  video.setAttribute('playsinline', '');
  await video.play();
  let native = null;
  if ('BarcodeDetector' in window) {
    try {
      const formats = await window.BarcodeDetector.getSupportedFormats();
      if (formats.includes('qr_code')) native = new window.BarcodeDetector({ formats: ['qr_code'] });
    } catch {
      native = null;
    }
  }
  const lib = native ? null : await loadJsQR();
  const canvas = document.createElement('canvas');
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  let running = true;
  let busy = false;
  const look = async () => {
    if (!running || busy || video.readyState < 2 || !video.videoWidth) return;
    busy = true;
    try {
      if (native) {
        for (const code of await native.detect(video)) if (code.rawValue) onText(code.rawValue);
      } else {
        // the middle of the picture, at most 900 pixels wide: enough for 57 squares
        const side = Math.min(video.videoWidth, video.videoHeight);
        const size = Math.min(side, 900);
        canvas.width = canvas.height = size;
        ctx.drawImage(video, (video.videoWidth - side) / 2, (video.videoHeight - side) / 2, side, side, 0, 0, size, size);
        const text = readImage(lib, ctx.getImageData(0, 0, size, size));
        if (text) onText(text);
      }
    } catch {
      /* this picture could not be read: the next one will */
    }
    busy = false;
  };
  const timer = setInterval(look, 180);
  return () => {
    running = false;
    clearInterval(timer);
    for (const track of stream.getTracks()) track.stop();
    video.srcObject = null;
  };
}
