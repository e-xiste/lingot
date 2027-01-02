/** Lecture d'un CSV RFC 4180 : virgules, guillemets doublés, retours à la ligne
 *  entre guillemets. Les lignes vides sont ignorées. */
export function parseCsv(text: string): string[][] {
  const rows: string[][] = []
  let row: string[] = []
  const field = /(?:"((?:[^"]|"")*)"|([^",\r\n]*))(,|\r?\n|$)/y
  field.lastIndex = text.charCodeAt(0) === 0xfeff ? 1 : 0
  while (field.lastIndex < text.length) {
    const at = field.lastIndex
    const match = field.exec(text)
    if (!match) throw new Error(`CSV mal formé au caractère ${at}`)
    row.push(match[1]?.replaceAll('""', '"') ?? match[2] ?? '')
    if (match[3] === ',') {
      // Une virgule finale annonce un dernier champ vide.
      if (field.lastIndex < text.length) continue
      row.push('')
    }
    if (row.length > 1 || row[0] !== '') rows.push(row)
    row = []
  }
  return rows
}
