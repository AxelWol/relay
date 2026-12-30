// Turns pages of a PDF into pictures. It runs apart from everything else and knows no keys, so a
// file made to attack the reader finds nothing here. It can be stopped at any time.
import init, { PdfFile } from './relay_pdf.js';

const ready = init();
let file;
onmessage = async ({ data: { n, op, bytes, page, width } }) => {
  try {
    await ready;
    if (op === 'open') file = new PdfFile(bytes);
    const answer = op === 'open' ? file.ratios() : op === 'page' ? file.png(page, width) : file.text(page);
    if (answer === undefined) throw new Error('unreadable');
    postMessage({ n, answer }, answer.buffer ? [answer.buffer] : []);
  } catch (e) {
    postMessage({ n, error: String(e) });
  }
};
