export type ColumnSchema = {
  name: string;
  db_type: string;
  nullable: boolean;
  primary_key: boolean;
  default_value?: string | null;
  auto_generated?: boolean;
};

export type TableSchema = {
  namespace?: string | null;
  name: string;
  columns: ColumnSchema[];
};

export type DatabaseIndex = {
  name: string;
  kind: string;
  definition: string;
  protected: boolean;
};

export type QueryResult = {
  columns: string[];
  rows: (string | null)[][];
  affected_rows: number;
  elapsed_ms: number;
  message: string;
};

export type FilterMode = 'exact' | 'contains';

export type TableFilter = {
  column: number;
  text: string;
  mode: FilterMode;
};

export function tableKey(table: TableSchema): string {
  return table.namespace ? `${table.namespace}.${table.name}` : table.name;
}

export function tableDisplayName(table: TableSchema): string {
  return table.namespace && table.namespace !== 'public' ? `${table.namespace}.${table.name}` : table.name;
}

export function quoteIdent(name: string, engine: string): string {
  const quote = engine === 'mysql' ? '`' : '"';
  return `${quote}${name.replaceAll(quote, quote + quote)}${quote}`;
}

export function qualifiedSource(table: TableSchema, engine: string): string {
  if (engine === 'postgres') {
    return `${quoteIdent(table.namespace || 'public', engine)}.${quoteIdent(table.name, engine)}`;
  }
  if (engine === 'remote_sqlite') {
    return `main.${quoteIdent(table.name, engine)}`;
  }
  return quoteIdent(table.name, engine);
}

export function isBinaryColumn(column: ColumnSchema): boolean {
  const type = column.db_type.toLowerCase();
  return ['blob', 'binary', 'bytea', 'bit(', 'geometry'].some(token => type.includes(token));
}

function toHexUtf8(value: string): string {
  const bytes = new TextEncoder().encode(value);
  let hex = '';
  for (const b of bytes) {
    hex += b.toString(16).padStart(2, '0');
  }
  return hex;
}

function isHexString(value: string): boolean {
  return value.length % 2 === 0 && /^[0-9a-fA-F]*$/.test(value);
}

export function sqlLiteral(value: string, engine: string): string {
  if (engine === 'postgres') {
    const escaped = value.replaceAll('\\', '\\\\').replaceAll("'", "''");
    return `E'${escaped}'`;
  }
  const hex = toHexUtf8(value);
  return engine === 'mysql' ? `CONVERT(X'${hex}' USING utf8mb4)` : `CAST(X'${hex}' AS TEXT)`;
}

export function decodeCellValue(raw: string | null, engine: string): string | null {
  if (raw === null) return null;
  if (engine !== 'remote_sqlite') return raw;
  const idx = raw.indexOf(':');
  if (idx < 0) return raw;
  const kind = raw.slice(0, idx);
  const hex = raw.slice(idx + 1);
  if (kind === 'null') return null;
  if (kind === 'blob') return `0x${hex}`;
  if (!isHexString(hex)) return raw;
  const bytes = new Uint8Array(hex.length / 2);
  for (let i = 0; i < bytes.length; i++) {
    bytes[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  }
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } catch {
    return `0x${hex}`;
  }
}

function projectionExpr(column: ColumnSchema, engine: string): string {
  const name = quoteIdent(column.name, engine);
  if (engine === 'postgres') return `CAST(${name} AS text)`;
  if (engine === 'remote_sqlite') {
    return `typeof(${name}) || ':' || hex(CASE WHEN typeof(${name}) = 'real' THEN printf('%!.26g', ${name}) ELSE ${name} END)`;
  }
  if (isBinaryColumn(column)) return `HEX(${name})`;
  return `CAST(${name} AS CHAR CHARACTER SET utf8mb4)`;
}

function mysqlOperand(text: string, field: ColumnSchema): string | null {
  const type = field.db_type.toLowerCase().split(/[(\s]/)[0];
  if (['bigint', 'int', 'integer', 'tinyint', 'smallint', 'mediumint', 'decimal', 'numeric', 'float', 'double', 'real', 'year'].includes(type)) {
    return /^[+-]?[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?$/.test(text) ? text : null;
  }
  if (isBinaryColumn(field)) {
    return isHexString(text) ? `X'${text}'` : null;
  }
  return sqlLiteral(text, 'mysql');
}

function operandExpr(raw: string, field: ColumnSchema, engine: string): string | null {
  if (engine === 'mysql') return mysqlOperand(raw, field);
  if (engine === 'postgres') return sqlLiteral(raw, engine);
  const idx = raw.indexOf(':');
  if (idx < 0) return null;
  const kind = raw.slice(0, idx);
  const hex = raw.slice(idx + 1);
  if (!isHexString(hex)) return null;
  const bytes = `X'${hex}'`;
  const text = `CAST(${bytes} AS TEXT)`;
  if (kind === 'blob') return bytes;
  if (kind === 'text') return `+${text}`;
  if (kind === 'integer') return `+CAST(${text} AS INTEGER)`;
  if (kind === 'real') {
    const decoded = decodeCellValue(raw, engine);
    if (decoded === 'Inf') return '9e999';
    if (decoded === '-Inf') return '-9e999';
    return `+CAST(${text} AS REAL)`;
  }
  return null;
}

export function primaryKeyIndices(table: TableSchema): number[] {
  const indices: number[] = [];
  table.columns.forEach((col, i) => {
    if (col.primary_key) indices.push(i);
  });
  return indices;
}

function matchingFilter(table: TableSchema, engine: string, filter: TableFilter | null): string | null {
  if (!filter || filter.column < 0 || filter.column >= table.columns.length || !filter.text) return null;
  const field = table.columns[filter.column];
  const column = quoteIdent(field.name, engine);
  const needle = sqlLiteral(filter.text, engine);
  if (filter.mode === 'exact') {
    if (engine === 'mysql') {
      const rhs = mysqlOperand(filter.text, field);
      return rhs ? `${column} = ${rhs}` : '1 = 0';
    }
    if (engine === 'postgres' && field.db_type === 'json') return `CAST(${column} AS text) = ${needle}`;
    return engine === 'remote_sqlite' ? `${column} = +${needle}` : `${column} = ${needle}`;
  }
  if (engine === 'postgres') return `strpos(CAST(${column} AS text), ${needle}) > 0`;
  return `instr(${column}, ${needle}) > 0`;
}

export function buildPageSQL(
  table: TableSchema,
  engine: string,
  pageIndex: number,
  pageSize: number,
  filter: TableFilter | null,
  sorting: number | null,
  descending: boolean,
): string {
  const source = qualifiedSource(table, engine);
  const keys = primaryKeyIndices(table);
  const fields = table.columns.map((col, idx) => `${projectionExpr(col, engine)} AS ${quoteIdent(`c${idx}`, engine)}`);
  const orderFields = keys.map(index => ({ index, desc: false }));
  if (sorting !== null && sorting >= 0 && sorting < table.columns.length) {
    const existing = orderFields.findIndex(item => item.index === sorting);
    if (existing >= 0) orderFields.splice(existing, 1);
    orderFields.unshift({ index: sorting, desc: descending });
  }
  const orderParts = orderFields.map(item => `${source}.${quoteIdent(table.columns[item.index].name, engine)}${item.desc ? ' DESC' : ' ASC'}`);
  if (!keys.length) {
    for (const col of table.columns) orderParts.push(`${projectionExpr(col, engine)} ASC`);
  }
  const where = matchingFilter(table, engine, filter);
  const whereClause = where ? ` WHERE ${where}` : '';
  const orderClause = orderParts.length ? ` ORDER BY ${orderParts.join(', ')}` : '';
  const offset = pageIndex * pageSize;
  const offsetClause = offset > 0 ? ` OFFSET ${offset}` : '';
  return `SELECT ${fields.join(', ')} FROM ${source}${whereClause}${orderClause} LIMIT ${pageSize + 1}${offsetClause}`;
}

export function buildCountSQL(table: TableSchema, engine: string, filter: TableFilter | null): string {
  const source = qualifiedSource(table, engine);
  const where = matchingFilter(table, engine, filter);
  return `SELECT COUNT(*) FROM ${source}${where ? ` WHERE ${where}` : ''}`;
}

export function canEditCell(table: TableSchema, engine: string, columnIndex: number, row: (string | null)[]): boolean {
  if (columnIndex < 0 || columnIndex >= table.columns.length || row.length !== table.columns.length) return false;
  const keys = primaryKeyIndices(table);
  if (!keys.length || keys.some(i => decodeCellValue(row[i], engine) === null)) return false;
  const field = table.columns[columnIndex];
  return !field.primary_key && !field.auto_generated && !isBinaryColumn(field) && !(engine === 'remote_sqlite' && row[columnIndex]?.startsWith('blob:'));
}

function matchingRow(table: TableSchema, engine: string, indices: number[], row: (string | null)[]): string {
  const keys = primaryKeyIndices(table);
  const identity = keys
    .map(i => {
      const raw = row[i];
      if (raw === null) return null;
      const rhs = operandExpr(raw, table.columns[i], engine);
      return rhs ? `${quoteIdent(table.columns[i].name, engine)} = ${rhs}` : null;
    })
    .filter((v): v is string => v !== null);
  const original = indices.map(i => {
    const expr = projectionExpr(table.columns[i], engine);
    const raw = row[i];
    if (raw === null) return `${expr} IS NULL`;
    return `${engine === 'mysql' ? 'BINARY ' : ''}${expr} = ${sqlLiteral(raw, engine)}`;
  });
  return [...identity, ...original].join(' AND ');
}

export function buildUpdateSQL(
  table: TableSchema,
  engine: string,
  columnIndex: number,
  row: (string | null)[],
  newValue: string | null,
): string | null {
  if (!canEditCell(table, engine, columnIndex, row)) return null;
  if (newValue === null && !table.columns[columnIndex].nullable) return null;
  const keys = primaryKeyIndices(table);
  const source = qualifiedSource(table, engine);
  const valueExpr = newValue === null ? 'NULL' : sqlLiteral(newValue, engine);
  return `UPDATE ${source} SET ${quoteIdent(table.columns[columnIndex].name, engine)} = ${valueExpr} WHERE ${matchingRow(table, engine, [...keys, columnIndex], row)}`;
}

export function buildDeleteSQL(table: TableSchema, engine: string, row: (string | null)[]): string | null {
  const keys = primaryKeyIndices(table);
  if (row.length !== table.columns.length || !keys.length || keys.some(i => decodeCellValue(row[i], engine) === null)) return null;
  const source = qualifiedSource(table, engine);
  return `DELETE FROM ${source} WHERE ${matchingRow(table, engine, table.columns.map((_, i) => i), row)}`;
}

export function buildInsertSQL(table: TableSchema, engine: string, supplied: Record<number, string | null>): string {
  const source = qualifiedSource(table, engine);
  const indices = Object.keys(supplied).map(Number).sort((a, b) => a - b);
  if (!indices.length) {
    return `INSERT INTO ${source} ${engine === 'mysql' ? '() VALUES ()' : 'DEFAULT VALUES'}`;
  }
  const names = indices.map(i => quoteIdent(table.columns[i].name, engine)).join(', ');
  const values = indices.map(i => supplied[i] === null ? 'NULL' : sqlLiteral(supplied[i] as string, engine)).join(', ');
  return `INSERT INTO ${source} (${names}) VALUES (${values})`;
}

export function indexListSQL(table: TableSchema, engine: string): string {
  const tableName = sqlLiteral(table.name, engine);
  if (engine === 'mysql') return `SHOW INDEX FROM ${qualifiedSource(table, engine)}`;
  if (engine === 'postgres') {
    const ns = sqlLiteral(table.namespace || 'public', engine);
    return `SELECT i.relname::text, CASE WHEN x.indisprimary THEN '主键' WHEN x.indisunique THEN '唯一' ELSE am.amname::text END, pg_get_indexdef(i.oid), CASE WHEN i.relispartition OR EXISTS (SELECT 1 FROM pg_constraint c WHERE c.conindid=i.oid AND c.conrelid=t.oid AND c.contype IN ('p','u','x')) THEN '1' ELSE '0' END FROM pg_index x JOIN pg_class i ON i.oid=x.indexrelid JOIN pg_class t ON t.oid=x.indrelid JOIN pg_namespace n ON n.oid=t.relnamespace JOIN pg_am am ON am.oid=i.relam WHERE t.relname=${tableName} AND n.nspname=${ns} ORDER BY i.relname`;
  }
  return `SELECT l.name, CASE WHEN l.origin='pk' THEN '主键' WHEN l."unique"=1 THEN '唯一' ELSE '普通' END, COALESCE(replace(replace(s.sql,char(10),' '),char(13),' '), (SELECT group_concat(name, ', ') FROM (SELECT name FROM pragma_index_info(l.name) ORDER BY seqno))), CASE WHEN l.origin='c' THEN '0' ELSE '1' END FROM pragma_index_list(${tableName}) l LEFT JOIN sqlite_master s ON s.type='index' AND s.name=l.name ORDER BY l.name`;
}

export function parseIndexes(result: QueryResult, engine: string): DatabaseIndex[] {
  if (engine !== 'mysql') {
    return result.rows
      .filter(row => row.length >= 4 && row[0] !== null)
      .map(row => ({
        name: row[0] || '',
        kind: row[1] || '',
        definition: row[2] || '',
        protected: row[3] === '1',
      }));
  }
  const lower = result.columns.map(c => c.toLowerCase());
  const field = (row: (string | null)[], key: string): string | null => {
    const i = lower.indexOf(key);
    return i >= 0 && i < row.length ? row[i] : null;
  };
  const groups = new Map<string, (string | null)[][]>();
  for (const row of result.rows) {
    const name = field(row, 'key_name') || '';
    const list = groups.get(name) || [];
    list.push(row);
    groups.set(name, list);
  }
  return Array.from(groups.entries())
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([name, rows]) => {
      const sorted = [...rows].sort((a, b) => Number(field(a, 'seq_in_index') || 0) - Number(field(b, 'seq_in_index') || 0));
      const definition = sorted
        .map(row => {
          const base = field(row, 'column_name') || field(row, 'expression') || '';
          const sub = field(row, 'sub_part');
          const desc = field(row, 'collation') === 'D' ? ' DESC' : '';
          return `${base}${sub ? `(${sub})` : ''}${desc}`;
        })
        .join(', ');
      const kind = name === 'PRIMARY' ? '主键' : field(sorted[0], 'non_unique') === '0' ? '唯一' : (field(sorted[0], 'index_type') || '普通');
      return { name, kind, definition, protected: name === 'PRIMARY' };
    });
}

export function createIndexSQL(table: TableSchema, engine: string, name: string, fields: string[], unique: boolean): string | null {
  const trimmed = name.trim();
  const validCols = new Set(table.columns.map(c => c.name));
  if (!trimmed || trimmed.includes('\0') || !fields.length || new Set(fields).size !== fields.length || !fields.every(f => validCols.has(f))) {
    return null;
  }
  const target = engine === 'remote_sqlite' ? quoteIdent(table.name, engine) : qualifiedSource(table, engine);
  return `CREATE ${unique ? 'UNIQUE ' : ''}INDEX ${quoteIdent(trimmed, engine)} ON ${target} (${fields.map(f => quoteIdent(f, engine)).join(', ')})`;
}

export function dropIndexSQL(table: TableSchema, engine: string, index: DatabaseIndex): string | null {
  if (index.protected) return null;
  if (engine === 'mysql') return `DROP INDEX ${quoteIdent(index.name, engine)} ON ${qualifiedSource(table, engine)}`;
  return `DROP INDEX ${engine === 'postgres' ? quoteIdent(table.namespace || 'public', engine) : 'main'}.${quoteIdent(index.name, engine)}`;
}

export function relationshipsSQL(engine: string): string {
  if (engine === 'mysql') {
    return 'SELECT TABLE_NAME, COLUMN_NAME, REFERENCED_TABLE_NAME, REFERENCED_COLUMN_NAME FROM information_schema.KEY_COLUMN_USAGE WHERE TABLE_SCHEMA = DATABASE() AND REFERENCED_TABLE_SCHEMA = DATABASE() ORDER BY TABLE_NAME, CONSTRAINT_NAME, ORDINAL_POSITION';
  }
  if (engine === 'postgres') {
    return "SELECT s.relname::text, a.attname::text, t.relname::text, b.attname::text, sn.nspname::text, tn.nspname::text FROM pg_constraint c JOIN pg_class s ON s.oid=c.conrelid JOIN pg_class t ON t.oid=c.confrelid JOIN pg_namespace sn ON sn.oid=s.relnamespace JOIN pg_namespace tn ON tn.oid=t.relnamespace CROSS JOIN LATERAL unnest(c.conkey,c.confkey) AS k(src,dst) JOIN pg_attribute a ON a.attrelid=c.conrelid AND a.attnum=k.src JOIN pg_attribute b ON b.attrelid=c.confrelid AND b.attnum=k.dst WHERE c.contype='f' AND sn.nspname !~ '^pg_' AND tn.nspname !~ '^pg_'";
  }
  return 'SELECT m.name AS src, child.name AS col, parent.name AS dst, target.name AS target FROM sqlite_master m JOIN pragma_foreign_key_list(m.name) f JOIN pragma_table_info(m.name) child ON child.name=f."from" COLLATE NOCASE JOIN sqlite_master parent ON parent.name=f."table" COLLATE NOCASE AND parent.type=\'table\' JOIN pragma_table_info(parent.name) target ON target.name=f."to" COLLATE NOCASE OR (f."to" IS NULL AND target.pk=f.seq+1) WHERE m.type=\'table\'';
}
