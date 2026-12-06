/**
 * Fichiers minimaux pour les pièces jointes (section 3.8). Les trois fichiers de base sont de
 * vrais fichiers lisibles ; `sized` les allonge par des octets pseudo-aléatoires fixes, placés
 * après la fin du fichier, pour atteindre une taille exacte.
 */

export type Upload = { name: string; mimeType: string; buffer: Buffer };
export type Kind = 'pdf' | 'png' | 'jpeg';

export const MAX_BYTES = 2_097_152;

export const CONTENT_TYPE: Record<Kind, string> = {
  pdf: 'application/pdf',
  png: 'image/png',
  jpeg: 'image/jpeg',
};

const PDF = Buffer.from(
  '%PDF-1.4\n' +
    '1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n' +
    '2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n' +
    '3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 72 72] >>\nendobj\n' +
    'xref\n0 4\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \n0000000115 00000 n \n' +
    'trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n186\n%%EOF\n',
  'latin1',
);

// Image 1 × 1, PNG puis JPEG.
const PNG = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGM4IScHAAK2AQU0pnWqAAAAAElFTkSuQmCC',
  'base64',
);
const JPEG = Buffer.from(
  '/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDABsSFBcUERsXFhceHBsgKEIrKCUlKFE6PTBCYFVlZF9VXVtqeJmBanGQc1tdhbWGkJ6jq62rZ4C8' +
    'ybqmx5moq6T/2wBDARweHigjKE4rK06kbl1upKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKT/wAAR' +
    'CAABAAEDASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEG' +
    'E1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWG' +
    'h4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEB' +
    'AQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYk' +
    'NOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0' +
    'tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oADAMBAAIRAxEAPwCjRRRXOewf/9k=',
  'base64',
);

const BASE: Record<Kind, Buffer> = { pdf: PDF, png: PNG, jpeg: JPEG };
const EXT: Record<Kind, string> = { pdf: 'pdf', png: 'png', jpeg: 'jpg' };

/** Octets pseudo-aléatoires fixes (toutes les valeurs de 0 à 255 y passent). */
function noise(length: number, seed: number): Buffer {
  const out = Buffer.alloc(length);
  let s = (seed * 2654435761) >>> 0 || 1;
  for (let i = 0; i < length; i++) {
    s ^= s << 13;
    s >>>= 0;
    s ^= s >>> 17;
    s ^= s << 5;
    s >>>= 0;
    out[i] = s & 0xff;
  }
  return out;
}

/** Un fichier minimal et lisible du type voulu, avec son nom et son type déclaré habituels. */
export function file(kind: Kind, name = `document.${EXT[kind]}`): Upload {
  return { name, mimeType: CONTENT_TYPE[kind], buffer: Buffer.from(BASE[kind]) };
}

/** Un fichier du type voulu, d'exactement `bytes` octets (au moins la taille du fichier de base). */
export function sized(kind: Kind, bytes: number, name = `document.${EXT[kind]}`, seed = 1): Upload {
  const base = BASE[kind];
  if (bytes < base.length) throw new Error(`sized : ${bytes} octets, moins que le fichier de base (${base.length})`);
  return { name, mimeType: CONTENT_TYPE[kind], buffer: Buffer.concat([base, noise(bytes - base.length, seed)]) };
}

/** Un contenu quelconque, pour les refus : ni PDF, ni PNG, ni JPEG. */
export function raw(content: string | Buffer, name: string, mimeType: string): Upload {
  return { name, mimeType, buffer: typeof content === 'string' ? Buffer.from(content, 'latin1') : content };
}
