'use strict';
/** Lecture d'un CSV (virgule, en-tête, guillemets doublés) en tableau d'objets. */
const fs = require('fs');

function parse(text) {
  const rows = [];
  let row = [];
  let field = '';
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"') {
        if (text[i + 1] === '"') {
          field += '"';
          i++;
        } else quoted = false;
      } else field += c;
    } else if (c === '"') quoted = true;
    else if (c === ',') {
      row.push(field);
      field = '';
    } else if (c === '\n') {
      row.push(field);
      rows.push(row);
      row = [];
      field = '';
    } else if (c !== '\r') field += c;
  }
  if (field !== '' || row.length) {
    row.push(field);
    rows.push(row);
  }
  return rows;
}

function read(file) {
  const [head, ...rows] = parse(fs.readFileSync(file, 'utf8').replace(/^﻿/, ''));
  return rows.map((r) => Object.fromEntries(head.map((h, i) => [h, r[i] ?? ''])));
}

/**
 * Parcourt un CSV ligne à ligne sans garder les lignes : fn(objet) pour chaque ligne. Pour les gros
 * fichiers (un million de lignes et plus) : le fichier est lu par morceaux de 16 Mio, jamais en entier
 * (une chaîne de plus de 512 Mio dépasse la limite de V8).
 */
function each(file, fn) {
  const { StringDecoder } = require('string_decoder');
  const decoder = new StringDecoder('utf8');
  const fd = fs.openSync(file, 'r');
  const buf = Buffer.alloc(16 * 1024 * 1024);
  let head = null;
  let row = [];
  let text = '';
  let first = true;
  const end = () => {
    if (!head) head = row;
    else fn(Object.fromEntries(head.map((h, i) => [h, row[i] ?? ''])));
    row = [];
  };
  const field = (f, escaped) => {
    if (f.startsWith('"')) f = f.slice(1, -1);
    row.push(escaped ? f.replace(/""/g, '"') : f);
  };
  try {
    for (;;) {
      const n = fs.readSync(fd, buf, 0, buf.length, null);
      const last = n === 0;
      text += last ? decoder.end() : decoder.write(buf.subarray(0, n));
      if (first) {
        text = text.replace(/^\uFEFF/, '');
        first = false;
      }
      // Découpe les enregistrements complets ; le reste (enregistrement inachevé) attend le morceau suivant.
      let start = 0; // début du champ en cours
      let recStart = 0; // début de l'enregistrement en cours
      let quoted = false;
      let escaped = false;
      row = [];
      for (let i = 0; i < text.length; i++) {
        const c = text.charCodeAt(i);
        if (quoted) {
          if (c === 34) {
            if (i + 1 >= text.length && !last) break; // guillemet en fin de morceau : on ne sait pas encore
            if (text.charCodeAt(i + 1) === 34) {
              escaped = true;
              i++;
            } else quoted = false;
          }
        } else if (c === 34) quoted = true;
        else if (c === 44 || c === 10) {
          field(text.slice(start, text.charCodeAt(i - 1) === 13 && c === 10 ? i - 1 : i), escaped);
          escaped = false;
          start = i + 1;
          if (c === 10) {
            end();
            recStart = i + 1;
          }
        }
      }
      if (last) {
        if (recStart < text.length) {
          row = [];
          // Dernier enregistrement sans saut de ligne final : on le relit en entier.
          const rest = text.slice(recStart);
          const r = parse(rest)[0] || [];
          row = r;
          end();
        }
        break;
      }
      text = text.slice(recStart);
      row = [];
    }
  } finally {
    fs.closeSync(fd);
  }
}

module.exports = { parse, read, each };
