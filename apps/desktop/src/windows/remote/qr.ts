// Version 8-L byte-mode symbols fit a pairing URI and its SHA-256 pin.
const size = 49;
const blockSize = 97;
const eccSize = 24;

function multiply(a: number, b: number) {
  let product = 0;
  for (let bit = 7; bit >= 0; bit--) {
    product = (product << 1) ^ ((product >>> 7) * 0x11d);
    if ((b >>> bit) & 1) product ^= a;
  }
  return product;
}

function parity(block: number[]) {
  const poly = Array<number>(eccSize).fill(0);
  poly[eccSize - 1] = 1;
  let root = 1;
  for (let k = 0; k < eccSize; k++) {
    for (let i = 0; i < eccSize; i++) poly[i] = multiply(poly[i],root) ^ (poly[i + 1] ?? 0);
    root = multiply(root,2);
  }
  const result = Array<number>(eccSize).fill(0);
  for (const byte of block) {
    const factor = byte ^ (result.shift() ?? 0);
    result.push(0);
    for (let i = 0; i < eccSize; i++) result[i] ^= multiply(poly[i],factor);
  }
  return result;
}

function payload(value: string) {
  const bytes = new TextEncoder().encode(value);
  if (bytes.length > 192) throw new Error("Pairing URI exceeds QR capacity");
  const bits: number[] = [];
  const append = (word: number,length: number) => {
    for (let i = length - 1; i >= 0; i--) bits.push((word >>> i) & 1);
  };
  append(4,4);
  append(bytes.length,8);
  for (const byte of bytes) append(byte,8);
  append(0,4);
  const data = [];
  for (let i = 0; i < bits.length; i += 8) {
    data.push(bits.slice(i,i + 8).reduce((byte,bit) => byte * 2 + bit,0));
  }
  for (let pad = 0; data.length < 2 * blockSize; pad++) data.push(pad % 2 ? 0x11 : 0xec);
  const left = data.slice(0,blockSize);
  const right = data.slice(blockSize);
  const interleave = (a: number[], b: number[]) => a.flatMap((word, index) => [word,b[index]]);
  return [...interleave(left,right),...interleave(parity(left),parity(right))];
}

export function pairingQr(value: string): string {
  const matrix = Array.from({length:size},() => Array<number>(size).fill(-1));
  const put = (x: number,y: number,dark: boolean) => {
    if (x >= 0 && y >= 0 && x < size && y < size) matrix[y][x] = Number(dark);
  };
  for (const [cx,cy] of [[3,3],[size - 4,3],[3,size - 4]]) {
    for (let dy = -4; dy <= 4; dy++) for (let dx = -4; dx <= 4; dx++) {
      const distance = Math.max(Math.abs(dx),Math.abs(dy));
      put(cx+dx,cy+dy,distance !== 2 && distance !== 4);
    }
  }
  for (let i = 8; i < size - 8; i++) {
    put(6,i,i % 2 === 0);
    put(i,6,i % 2 === 0);
  }
  for (const x of [6,24,42]) for (const y of [6,24,42]) {
    if ((x === 6 && y !== 24) || (x === 42 && y === 6)) continue;
    for (let dy = -2; dy <= 2; dy++) for (let dx = -2; dx <= 2; dx++) {
      put(x+dx,y+dy,Math.max(Math.abs(dx),Math.abs(dy)) !== 1);
    }
  }

  const format = (i: number) => Boolean((0x77c4 >>> i) & 1);
  for (let i = 0; i < 6; i++) put(8,i,format(i));
  put(8,7,format(6));
  put(8,8,format(7));
  put(7,8,format(8));
  for (let i = 9; i < 15; i++) put(14-i,8,format(i));
  for (let i = 0; i < 8; i++) put(size-1-i,8,format(i));
  for (let i = 8; i < 15; i++) put(8,size-15+i,format(i));
  put(8,size-8,true);
  for (let i = 0; i < 18; i++) {
    const a = size - 11 + i % 3;
    const b = Math.floor(i / 3);
    const bit = Boolean((0x85bc >>> i) & 1);
    put(a,b,bit);
    put(b,a,bit);
  }

  const codewords = payload(value);
  let bit = 0;
  let up = true;
  for (let right = size - 1; right > 0; right -= 2) {
    if (right === 6) right--;
    for (let row = 0; row < size; row++) {
      const y = up ? size - 1 - row : row;
      for (const x of [right,right-1]) {
        if (matrix[y][x] !== -1) continue;
        const raw = ((codewords[bit >>> 3] ?? 0) >>> (7 - (bit & 7))) & 1;
        matrix[y][x] = raw ^ Number((x+y) % 2 === 0);
        bit++;
      }
    }
    up = !up;
  }
  return matrix.flatMap((row,y) => row.flatMap((dark,x) => dark === 1 ? ["M"+(x+4)+" "+(y+4)+"h1v1h-1z"] : [])).join("");
}
