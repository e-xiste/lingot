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
 * fichiers (un million de lignes et plus), où `read` garderait tout en mémoire.
 */
function each(file, fn) {
  const text = fs.readFileSync(file, 'utf8').replace(/^\uFEFF/, '');
  let head = null;
  let row = [];
  let start = 0;
  let quoted = false;
  let escaped = false; // le champ en cours contient un guillemet doublé
  const end = () => {
    if (!head) head = row;
    else fn(Object.fromEntries(head.map((h, i) => [h, row[i] ?? ''])));
    row = [];
  };
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    if (quoted) {
      if (c === 34) {
        if (text.charCodeAt(i + 1) === 34) {
          escaped = true;
          i++;
        } else quoted = false;
      }
    } else if (c === 34) quoted = true;
    else if (c === 44 || c === 10) {
      let f = text.slice(start, text.charCodeAt(i - 1) === 13 && c === 10 ? i - 1 : i);
      if (f.startsWith('"')) f = f.slice(1, -1);
      if (escaped) f = f.replace(/""/g, '"');
      row.push(f);
      escaped = false;
      start = i + 1;
      if (c === 10) end();
    }
  }
  if (start < text.length) {
    let f = text.slice(start);
    if (f.startsWith('"')) f = f.slice(1, -1);
    row.push(escaped ? f.replace(/""/g, '"') : f);
    end();
  }
}

module.exports = { parse, read, each };
