import React, { useEffect, useMemo, useState } from 'react';
import { save } from '@tauri-apps/plugin-dialog';
import { message, request } from './api';
import { tableQuery } from './queryPolicy';
import { ContextMenu, ContextMenuState } from './ContextMenu';
import { ModalScrim } from './ModalScrim';
import {
  buildCountSQL,
  buildDeleteSQL,
  buildInsertSQL,
  buildPageSQL,
  buildUpdateSQL,
  canEditCell,
  createIndexSQL,
  DatabaseIndex,
  decodeCellValue,
  dropIndexSQL,
  indexListSQL,
  parseIndexes,
  primaryKeyIndices,
  qualifiedSource,
  QueryResult,
  relationshipsSQL,
  TableFilter,
  tableDisplayName,
  tableKey,
  TableSchema,
} from './databaseQuery';

export function ObjectsView({
  tables,
  onOpenData,
  onOpenStructure,
  onContextMenu,
}: {
  tables: TableSchema[];
  onOpenData: (table: TableSchema) => void;
  onOpenStructure: (table: TableSchema) => void;
  onContextMenu: (table: TableSchema, x: number, y: number) => void;
}) {
  if (!tables.length) {
    return <p className="muted db-empty-state">没有匹配的数据表</p>;
  }
  return (
    <div className="scroll db-objects-wrap">
      <table className="data-table">
        <thead>
          <tr>
            <th>表名</th>
            <th className="num">字段数</th>
            <th>主键</th>
            <th className="actions">操作</th>
          </tr>
        </thead>
        <tbody>
          {tables.map(table => {
            const key = tableKey(table);
            const pks = table.columns.filter(c => c.primary_key).map(c => c.name).join(', ');
            return (
              <tr
                key={key}
                onContextMenu={event => {
                  event.preventDefault();
                  onContextMenu(table, event.clientX, event.clientY);
                }}
              >
                <td>
                  <button type="button" className="db-table-link" onClick={() => onOpenData(table)}>
                    ▦ {tableDisplayName(table)}
                  </button>
                </td>
                <td className="num">{table.columns.length}</td>
                <td className="mono">{pks || '—'}</td>
                <td className="actions">
                  <button type="button" onClick={() => onOpenData(table)}>表数据</button>
                  <button type="button" onClick={() => onOpenStructure(table)}>结构与索引</button>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

export function DatabaseTableGrid({
  connectionId,
  databaseName,
  engine,
  table,
  pageSize,
  timeoutMs,
  readOnly,
  navigationLocked,
  onLockChange,
  onNotice,
}: {
  connectionId: string;
  databaseName: string;
  engine: string;
  table: TableSchema;
  pageSize: number;
  timeoutMs: number;
  readOnly: boolean;
  navigationLocked: boolean;
  onLockChange: (locked: boolean) => void;
  onNotice: (text: string) => void;
}) {
  const effectivePageSize = Math.max(1, Math.floor(pageSize || 200));
  const [rows, setRows] = useState<(string | null)[][]>([]);
  const [resultCols, setResultCols] = useState<string[]>([]);
  const [page, setPage] = useState(0);
  const [pageEntry, setPageEntry] = useState('1');
  const [hasNext, setHasNext] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const [selected, setSelected] = useState<{ row: number; col: number } | null>(null);
  const [editing, setEditing] = useState<{ row: number; col: number } | null>(null);
  const [expanded, setExpanded] = useState<{ row: number; col: number } | null>(null);
  const [draft, setDraft] = useState('');
  const [isNull, setIsNull] = useState(false);
  const [pending, setPending] = useState<{ row: number; col: number } | null>(null);
  const [staged, setStaged] = useState<string | null>(null);
  const [rowChange, setRowChange] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [filter, setFilter] = useState<TableFilter | null>(null);
  const [showFilter, setShowFilter] = useState(false);
  const [filterColumn, setFilterColumn] = useState(0);
  const [filterMode, setFilterMode] = useState<'exact' | 'contains'>('contains');
  const [filterText, setFilterText] = useState('');
  const [sorting, setSorting] = useState<number | null>(null);
  const [descending, setDescending] = useState(false);
  const [hidden, setHidden] = useState<number[]>([]);
  const [showColumns, setShowColumns] = useState(false);
  const [showInsert, setShowInsert] = useState(false);
  const [insertValues, setInsertValues] = useState<Record<number, { included: boolean; isNull: boolean; value: string }>>({});
  const [lastSQL, setLastSQL] = useState('');
  const [cellMenu, setCellMenu] = useState<(ContextMenuState & { row: number; col: number }) | null>(null);

  const schemaCols = table.columns;
  const hasSchemaCols = schemaCols.length > 0;
  const displayCols = useMemo(
    () => (hasSchemaCols ? schemaCols.map(c => ({ name: c.name, db_type: c.db_type, nullable: c.nullable, primary_key: c.primary_key, auto_generated: c.auto_generated })) : resultCols.map(name => ({ name, db_type: '', nullable: true, primary_key: false, auto_generated: false }))),
    [hasSchemaCols, schemaCols, resultCols],
  );
  const pkIndices = useMemo(() => primaryKeyIndices(table), [table]);
  const visibleIndices = useMemo(() => displayCols.map((_, i) => i).filter(i => !hidden.includes(i)), [displayCols, hidden]);
  const dirty = pending !== null || rowChange !== null;

  async function exec(sql: string, ro: boolean, singleRowWrite = false): Promise<QueryResult> {
    return request<QueryResult>('database.query', {
      id: connectionId,
      database_name: databaseName,
      input: {
        sql,
        read_only: ro,
        timeout_ms: timeoutMs,
        ...(singleRowWrite ? { single_row_write: true } : {}),
      },
    });
  }

  function resetEdit() {
    setEditing(null);
    setPending(null);
    setStaged(null);
    setRowChange(null);
    setDeleting(false);
    onLockChange(false);
  }

  async function loadPage(
    targetPage: number,
    options?: {
      last?: boolean;
      filterOverride?: TableFilter | null;
      sortingOverride?: number | null;
      descendingOverride?: boolean;
    },
  ) {
    if (targetPage < 0) return;
    const activeFilter = options && 'filterOverride' in options ? options.filterOverride ?? null : filter;
    const activeSort = options && 'sortingOverride' in options ? options.sortingOverride ?? null : sorting;
    const activeDesc = options && 'descendingOverride' in options ? Boolean(options.descendingOverride) : descending;
    setLoading(true);
    setError('');
    try {
      let pageIdx = targetPage;
      if (options?.last && hasSchemaCols) {
        const countRes = await exec(buildCountSQL(table, engine, activeFilter), true);
        const total = Number(countRes.rows[0]?.[0] ?? 0);
        pageIdx = Math.max(0, Math.floor(Math.max(0, total - 1) / effectivePageSize));
      }
      const useSimple = pageIdx === 0 && !activeFilter && activeSort === null && (engine !== 'remote_sqlite' || !hasSchemaCols);
      const sourceName = engine === 'postgres' && table.namespace ? `${table.namespace}.${table.name}` : table.name;
      const sql = useSimple
        ? (engine === 'postgres' && table.namespace
            ? `SELECT * FROM ${qualifiedSource(table, engine)}\nLIMIT ${Math.max(1, effectivePageSize)}`
            : tableQuery(sourceName, engine, effectivePageSize))
        : buildPageSQL(table, engine, pageIdx, effectivePageSize, activeFilter, activeSort, activeDesc);
      const res = await exec(sql, true);
      const rawCols = res.columns || [];
      let normalizedRows = res.rows || [];
      if (useSimple && hasSchemaCols && rawCols.length === schemaCols.length) {
        const lowerRaw = rawCols.map(c => c.toLowerCase());
        const mapping = schemaCols.map(c => lowerRaw.indexOf(c.name.toLowerCase()));
        if (mapping.every(idx => idx >= 0)) {
          normalizedRows = normalizedRows.map(r => mapping.map(idx => r[idx] ?? null));
        }
      }
      if (useSimple) {
        setResultCols(rawCols);
        setRows(normalizedRows);
        setHasNext(hasSchemaCols && normalizedRows.length >= effectivePageSize);
      } else {
        setResultCols(schemaCols.map(c => c.name));
        const sliced = normalizedRows.slice(0, effectivePageSize);
        setRows(sliced);
        setHasNext(normalizedRows.length > effectivePageSize);
      }
      setPage(pageIdx);
      setPageEntry(String(pageIdx + 1));
      setLastSQL(sql);
      setSelected(null);
    } catch (err) {
      setError(message(err));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    resetEdit();
    setFilter(null);
    setFilterText('');
    setSorting(null);
    setDescending(false);
    setHidden([]);
    void loadPage(0, { filterOverride: null, sortingOverride: null, descendingOverride: false });
  }, [connectionId, databaseName, engine, table.namespace, table.name]);

  function getDisplayValue(rowIdx: number, colIdx: number): string | null {
    if (pending && pending.row === rowIdx && pending.col === colIdx) return staged;
    const raw = rows[rowIdx]?.[colIdx] ?? null;
    return hasSchemaCols ? decodeCellValue(raw, engine) : raw;
  }

  function isCellEditable(rowIdx: number, colIdx: number): boolean {
    if (readOnly || loading || dirty || !hasSchemaCols || !rows[rowIdx]) return false;
    return canEditCell(table, engine, colIdx, rows[rowIdx]);
  }

  function startEdit(rowIdx: number, colIdx: number) {
    if (!isCellEditable(rowIdx, colIdx) || editing) return;
    const currentVal = getDisplayValue(rowIdx, colIdx);
    setSelected({ row: rowIdx, col: colIdx });
    if (currentVal !== null && (currentVal.includes('\n') || currentVal.length > 120)) {
      setDraft(currentVal);
      setIsNull(false);
      setExpanded({ row: rowIdx, col: colIdx });
      return;
    }
    setDraft(currentVal ?? '');
    setIsNull(currentVal === null);
    setEditing({ row: rowIdx, col: colIdx });
    onLockChange(true);
  }

  function openExpand(rowIdx: number, colIdx: number) {
    if (loading || editing) return;
    const currentVal = getDisplayValue(rowIdx, colIdx);
    setSelected({ row: rowIdx, col: colIdx });
    setDraft(currentVal ?? '');
    setIsNull(currentVal === null);
    setExpanded({ row: rowIdx, col: colIdx });
  }

  function stageEdit(rowIdx: number, colIdx: number, newValue: string | null) {
    setEditing(null);
    const oldVal = getDisplayValue(rowIdx, colIdx);
    if (newValue !== oldVal && isCellEditable(rowIdx, colIdx)) {
      setPending({ row: rowIdx, col: colIdx });
      setStaged(newValue);
      onLockChange(true);
    } else {
      onLockChange(false);
    }
  }

  function stageDelete(rowIdx: number) {
    if (readOnly || !pkIndices.length || !hasSchemaCols || navigationLocked || loading || !rows[rowIdx]) return;
    const sql = buildDeleteSQL(table, engine, rows[rowIdx]);
    if (!sql) return;
    setRowChange(sql);
    setDeleting(true);
    onLockChange(true);
  }

  async function commitChanges() {
    if (loading || readOnly) return;
    const updateSql = pending ? buildUpdateSQL(table, engine, pending.col, rows[pending.row], staged) : null;
    const sql = rowChange ?? updateSql;
    if (!sql) return;
    setLoading(true);
    setError('');
    try {
      const res = await exec(sql, false, true);
      if (res.affected_rows !== 1) {
        setError('记录已变化或写入未生效，请撤销修改并刷新。');
        setLoading(false);
        return;
      }
      resetEdit();
      onNotice(deleting ? '已删除 1 条记录' : rowChange ? '已新增 1 条记录' : '已更新 1 处记录');
      setLoading(false);
      await loadPage(page);
    } catch (err) {
      setError(message(err));
      setLoading(false);
    }
  }

  function applyFilter(clear = false) {
    const next = clear || !filterText ? null : { column: filterColumn, text: filterText, mode: filterMode };
    if (clear) setFilterText('');
    setFilter(next);
    setShowFilter(false);
    void loadPage(0, { filterOverride: next });
  }

  function toggleSort(colIdx: number) {
    if (navigationLocked || loading || !hasSchemaCols) return;
    const nextDesc = sorting === colIdx && !descending;
    setSorting(colIdx);
    setDescending(nextDesc);
    void loadPage(0, { sortingOverride: colIdx, descendingOverride: nextDesc });
  }

  function openInsertDialog() {
    const init: Record<number, { included: boolean; isNull: boolean; value: string }> = {};
    table.columns.forEach((_, idx) => {
      init[idx] = { included: false, isNull: false, value: '' };
    });
    setInsertValues(init);
    setShowInsert(true);
  }

  function submitInsert() {
    const supplied: Record<number, string | null> = {};
    Object.entries(insertValues).forEach(([k, v]) => {
      if (v.included) supplied[Number(k)] = v.isNull ? null : v.value;
    });
    setRowChange(buildInsertSQL(table, engine, supplied));
    setDeleting(false);
    setShowInsert(false);
    onLockChange(true);
  }

  const startNum = rows.length ? page * effectivePageSize + 1 : 0;
  const endNum = page * effectivePageSize + rows.length;
  const statusHint = dirty
    ? (deleting ? '待删除 1 行' : rowChange ? '待新增 1 行' : '1 处待提交')
    : rows.length ? `${startNum}–${endNum} 条记录` : '0 条记录';

  return (
    <div className="db-grid-container">
      <div className="toolbar db-grid-toolbar">
        <strong>▦ {tableDisplayName(table)}</strong>
        <button type="button" disabled={!selected || !isCellEditable(selected.row, selected.col)} onClick={() => selected && startEdit(selected.row, selected.col)}>编辑单元格</button>
        <button type="button" disabled={!selected || dirty || !!editing} onClick={() => selected && openExpand(selected.row, selected.col)}>展开全文</button>
        <button type="button" aria-pressed={!!filter} disabled={navigationLocked || loading || !hasSchemaCols} onClick={() => setShowFilter(v => !v)}>
          {filter ? '筛选中' : '筛选记录'}
        </button>
        <button type="button" aria-pressed={showColumns} disabled={navigationLocked || loading || !displayCols.length} onClick={() => setShowColumns(v => !v)}>
          显示列
        </button>
        <span className="spacer" />
        <small className="muted">
          {readOnly ? '只读模式已开启' : !pkIndices.length ? '只读 · 无主键' : '可编辑 · 双击单元格'}
        </small>
        <button type="button" disabled={navigationLocked || loading} onClick={() => void loadPage(page)}>刷新数据</button>
      </div>

      {showFilter && hasSchemaCols && (
        <div className="toolbar db-inline-popover">
          <select aria-label="筛选字段" value={filterColumn} onChange={e => setFilterColumn(Number(e.target.value))}>
            {table.columns.map((c, idx) => <option key={c.name} value={idx}>{c.name}</option>)}
          </select>
          <select aria-label="匹配方式" value={filterMode} onChange={e => setFilterMode(e.target.value as 'exact' | 'contains')}>
            <option value="contains">包含文本</option>
            <option value="exact">精确匹配</option>
          </select>
          <input aria-label="筛选字段值" placeholder="输入字段值…" value={filterText} onChange={e => setFilterText(e.target.value)} onKeyDown={e => { if (e.key === 'Enter') applyFilter(false); }} />
          <button type="button" className="primary" onClick={() => applyFilter(false)}>应用筛选</button>
          <button type="button" onClick={() => applyFilter(true)}>清除筛选</button>
        </div>
      )}

      {showColumns && (
        <div className="toolbar db-inline-popover db-columns-popover">
          {displayCols.map((col, idx) => {
            const visible = !hidden.includes(idx);
            return (
              <label key={idx} className="check">
                <input
                  type="checkbox"
                  checked={visible}
                  onChange={e => {
                    if (e.target.checked) setHidden(prev => prev.filter(i => i !== idx));
                    else if (visibleIndices.length > 1) setHidden(prev => [...prev, idx]);
                  }}
                />
                {col.name}
              </label>
            );
          })}
        </div>
      )}

      {error && <p className="error" role="alert">{error}</p>}

      <div className="scroll db-grid-scroll">
        <table className="data-table db-editable-table">
          <thead>
            <tr>
              {visibleIndices.map(colIdx => {
                const col = displayCols[colIdx];
                const isSorted = sorting === colIdx;
                return (
                  <th
                    key={colIdx}
                    className={hasSchemaCols ? 'sortable-th' : undefined}
                    title={hasSchemaCols ? '点击按此列排序' : undefined}
                    onClick={() => toggleSort(colIdx)}
                  >
                    <div className="db-th-main">
                      <span>{col.primary_key ? '◆ ' : ''}{col.name}</span>
                      {isSorted && <span>{descending ? ' ▼' : ' ▲'}</span>}
                    </div>
                    {col.db_type && <small>{col.db_type}</small>}
                  </th>
                );
              })}
            </tr>
          </thead>
          <tbody>
            {loading && !rows.length ? (
              <tr><td colSpan={Math.max(1, visibleIndices.length)} className="muted center">加载中…</td></tr>
            ) : rows.length === 0 ? (
              <tr><td colSpan={Math.max(1, visibleIndices.length)} className="muted center">暂无记录</td></tr>
            ) : rows.map((_, rowIdx) => (
              <tr key={rowIdx} className={selected?.row === rowIdx ? 'db-row-selected' : undefined}>
                {visibleIndices.map(colIdx => {
                  const val = getDisplayValue(rowIdx, colIdx);
                  const isSel = selected?.row === rowIdx && selected?.col === colIdx;
                  const isEditingCell = editing?.row === rowIdx && editing?.col === colIdx;
                  const isPendingCell = pending?.row === rowIdx && pending?.col === colIdx;
                  return (
                    <td
                      key={colIdx}
                      className={`${isSel ? 'db-cell-selected' : ''} ${isPendingCell ? 'db-cell-pending' : ''}`}
                      title={val === null ? 'NULL' : String(val)}
                      onClick={() => { if (!editing && !dirty) setSelected({ row: rowIdx, col: colIdx }); }}
                      onDoubleClick={() => startEdit(rowIdx, colIdx)}
                      onContextMenu={event => {
                        event.preventDefault();
                        if (!editing && !dirty) setSelected({ row: rowIdx, col: colIdx });
                        setCellMenu({ x: event.clientX, y: event.clientY, label: `${displayCols[colIdx]?.name || '单元格'} 操作`, row: rowIdx, col: colIdx });
                      }}
                    >
                      {isEditingCell ? (
                        <div className="db-inline-editor">
                          <input
                            autoFocus
                            value={draft}
                            placeholder={isNull ? 'NULL' : ''}
                            onChange={e => { setDraft(e.target.value); setIsNull(false); }}
                            onKeyDown={e => {
                              if (e.key === 'Enter') stageEdit(rowIdx, colIdx, isNull ? null : draft);
                              if (e.key === 'Escape') resetEdit();
                            }}
                          />
                          {displayCols[colIdx]?.nullable && (
                            <button type="button" onClick={() => stageEdit(rowIdx, colIdx, null)}>NULL</button>
                          )}
                          <button type="button" className="primary" onClick={() => stageEdit(rowIdx, colIdx, isNull ? null : draft)}>确定</button>
                        </div>
                      ) : (val === null ? <em>NULL</em> : val)}
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      <div className="toolbar db-grid-footer">
        <button type="button" disabled={readOnly || !pkIndices.length || navigationLocked || loading} onClick={openInsertDialog}>+ 新增记录</button>
        <button type="button" disabled={readOnly || !pkIndices.length || !selected || navigationLocked || loading} onClick={() => selected && stageDelete(selected.row)}>- 删除行</button>
        <button type="button" className="primary" disabled={!dirty || readOnly || loading} onClick={() => void commitChanges()}>提交修改</button>
        <button type="button" disabled={(!dirty && !editing) || loading} onClick={resetEdit}>撤销修改</button>
        <small className="muted" title={lastSQL}>{statusHint}</small>
        <span className="spacer" />
        <small className="muted">{effectivePageSize} 条/页</small>
        <button type="button" disabled={page === 0 || navigationLocked || loading} onClick={() => void loadPage(0)}>首页</button>
        <button type="button" disabled={page === 0 || navigationLocked || loading} onClick={() => void loadPage(page - 1)}>上一页</button>
        <input
          className="db-page-input"
          aria-label="页码"
          value={pageEntry}
          disabled={navigationLocked || loading}
          onChange={e => setPageEntry(e.target.value)}
          onKeyDown={e => {
            if (e.key === 'Enter') {
              const n = parseInt(pageEntry, 10);
              if (Number.isFinite(n) && n > 0) void loadPage(n - 1);
              else setPageEntry(String(page + 1));
            }
          }}
        />
        <button type="button" disabled={!hasNext || navigationLocked || loading} onClick={() => void loadPage(page + 1)}>下一页</button>
        <button type="button" disabled={!hasNext || navigationLocked || loading || !hasSchemaCols} onClick={() => void loadPage(page, { last: true })}>末页</button>
      </div>

      <ContextMenu state={cellMenu} onClose={() => setCellMenu(null)}>
        {cellMenu && (
          <>
            <button
              role="menuitem"
              onClick={() => {
                const val = getDisplayValue(cellMenu.row, cellMenu.col);
                setCellMenu(null);
                void navigator.clipboard.writeText(val ?? 'NULL').then(() => onNotice('已复制单元格内容')).catch(err => setError(message(err)));
              }}
            >
              复制单元格内容
            </button>
            <button
              role="menuitem"
              onClick={() => {
                const target = cellMenu;
                setCellMenu(null);
                openExpand(target.row, target.col);
              }}
            >
              展开查看全文
            </button>
            {isCellEditable(cellMenu.row, cellMenu.col) && (
              <>
                <div className="asset-menu-divider" />
                <button
                  role="menuitem"
                  onClick={() => {
                    const target = cellMenu;
                    setCellMenu(null);
                    startEdit(target.row, target.col);
                  }}
                >
                  编辑单元格
                </button>
                {displayCols[cellMenu.col]?.nullable && (
                  <button
                    role="menuitem"
                    onClick={() => {
                      const target = cellMenu;
                      setCellMenu(null);
                      stageEdit(target.row, target.col, null);
                    }}
                  >
                    设为 NULL
                  </button>
                )}
              </>
            )}
            {!readOnly && pkIndices.length > 0 && !navigationLocked && (
              <>
                <div className="asset-menu-divider" />
                <button
                  role="menuitem"
                  className="danger-item"
                  onClick={() => {
                    const row = cellMenu.row;
                    setCellMenu(null);
                    stageDelete(row);
                  }}
                >
                  暂存删除该行
                </button>
              </>
            )}
          </>
        )}
      </ContextMenu>

      {expanded && (
        <ModalScrim dismissible onClose={() => setExpanded(null)}>
          <section className="dialog wide" role="dialog" aria-label="字段全文">
            <div className="dialog-heading">
              <h2>{tableDisplayName(table)} · {displayCols[expanded.col]?.name}</h2>
              <button type="button" onClick={() => setExpanded(null)}>关闭</button>
            </div>
            <textarea
              className="sql-editor"
              style={{ minHeight: 240 }}
              readOnly={!isCellEditable(expanded.row, expanded.col)}
              disabled={isNull}
              value={isNull ? 'NULL' : draft}
              onChange={e => { setDraft(e.target.value); setIsNull(false); }}
            />
            <div className="dialog-actions">
              {isCellEditable(expanded.row, expanded.col) && displayCols[expanded.col]?.nullable && (
                <label className="check">
                  <input type="checkbox" checked={isNull} onChange={e => setIsNull(e.target.checked)} />
                  NULL
                </label>
              )}
              <button type="button" onClick={() => void navigator.clipboard.writeText(isNull ? 'NULL' : draft).then(() => onNotice('已复制字段全文'))}>复制全文</button>
              <span className="spacer" />
              <button type="button" onClick={() => setExpanded(null)}>关闭</button>
              {isCellEditable(expanded.row, expanded.col) && (
                <button type="button" className="primary" onClick={() => { stageEdit(expanded.row, expanded.col, isNull ? null : draft); setExpanded(null); }}>暂存修改</button>
              )}
            </div>
          </section>
        </ModalScrim>
      )}

      {showInsert && (
        <ModalScrim dismissible onClose={() => setShowInsert(false)}>
          <section className="dialog wide" role="dialog" aria-label="新增记录">
            <div className="dialog-heading">
              <h2>新增记录 · {tableDisplayName(table)}</h2>
              <button type="button" onClick={() => setShowInsert(false)}>取消</button>
            </div>
            <p className="muted">勾选要填写的字段，未勾选的字段使用数据库默认值。</p>
            <div className="db-insert-fields">
              {table.columns.map((col, idx) => {
                if (col.auto_generated) return null;
                const entry = insertValues[idx] || { included: false, isNull: false, value: '' };
                return (
                  <div className="db-insert-row" key={col.name}>
                    <label className="check">
                      <input
                        type="checkbox"
                        checked={entry.included}
                        onChange={e => setInsertValues(prev => ({ ...prev, [idx]: { ...entry, included: e.target.checked } }))}
                      />
                      <span className="mono">{col.name}</span>
                    </label>
                    <input
                      disabled={!entry.included || entry.isNull}
                      placeholder={col.db_type}
                      value={entry.value}
                      onChange={e => setInsertValues(prev => ({ ...prev, [idx]: { ...entry, value: e.target.value } }))}
                    />
                    {col.nullable && (
                      <label className="check">
                        <input
                          type="checkbox"
                          disabled={!entry.included}
                          checked={entry.included && entry.isNull}
                          onChange={e => setInsertValues(prev => ({ ...prev, [idx]: { ...entry, isNull: e.target.checked } }))}
                        />
                        NULL
                      </label>
                    )}
                  </div>
                );
              })}
            </div>
            <div className="dialog-actions">
              <button type="button" onClick={() => setShowInsert(false)}>取消</button>
              <button type="button" className="primary" disabled={readOnly} onClick={submitInsert}>暂存新增</button>
            </div>
          </section>
        </ModalScrim>
      )}
    </div>
  );
}

export async function exportTableSQL({
  connectionId,
  databaseName,
  table,
  withData,
}: {
  connectionId: string;
  databaseName: string;
  table: TableSchema;
  withData: boolean;
}): Promise<string | null> {
  const defaultName = `${table.name.replaceAll('/', '_')}${withData ? '-data.sql' : '-schema.sql'}`;
  const path = await save({ defaultPath: defaultName, filters: [{ name: 'SQL 文件', extensions: ['sql'] }] });
  if (typeof path !== 'string') return null;
  await request('database.export_table', {
    id: connectionId,
    database_name: databaseName,
    namespace: table.namespace || 'public',
    table: table.name,
    data: withData,
    path,
  });
  return path;
}

export function DatabaseStructureView({
  connectionId,
  databaseName,
  engine,
  table,
  readOnly,
  timeoutMs,
  onNotice,
}: {
  connectionId: string;
  databaseName: string;
  engine: string;
  table: TableSchema;
  readOnly: boolean;
  timeoutMs: number;
  onNotice: (text: string) => void;
}) {
  const [indexes, setIndexes] = useState<DatabaseIndex[]>([]);
  const [selectedIndex, setSelectedIndex] = useState('');
  const [loading, setLoading] = useState(false);
  const [msg, setMsg] = useState('');
  const [failed, setFailed] = useState(false);
  const [adding, setAdding] = useState(false);
  const [indexName, setIndexName] = useState('');
  const [indexFields, setIndexFields] = useState<string[]>([]);
  const [unique, setUnique] = useState(false);

  async function reload() {
    setLoading(true);
    setFailed(false);
    try {
      const res = await request<QueryResult>('database.query', {
        id: connectionId,
        database_name: databaseName,
        input: { sql: indexListSQL(table, engine), read_only: true, timeout_ms: timeoutMs },
      });
      const parsed = parseIndexes(res, engine);
      setIndexes(parsed);
      setSelectedIndex('');
      setMsg(parsed.length ? '' : '没有独立索引');
    } catch (err) {
      setIndexes([]);
      setSelectedIndex('');
      setFailed(true);
      setMsg(message(err));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void reload();
  }, [connectionId, databaseName, engine, table.namespace, table.name]);

  async function runIndexDDL(sql: string) {
    setLoading(true);
    setFailed(false);
    try {
      await request('database.query', {
        id: connectionId,
        database_name: databaseName,
        input: { sql, read_only: false, timeout_ms: timeoutMs },
      });
      await reload();
    } catch (err) {
      setFailed(true);
      setMsg(message(err));
      setLoading(false);
    }
  }

  async function handleExport(withData: boolean) {
    try {
      const path = await exportTableSQL({ connectionId, databaseName, table, withData });
      if (path) {
        setFailed(false);
        setMsg(`已导出至 ${path}`);
        onNotice(`已导出至 ${path}`);
      }
    } catch (err) {
      setFailed(true);
      setMsg(message(err));
    }
  }

  const activeIndex = indexes.find(item => item.name === selectedIndex);

  return (
    <div className="db-structure-wrap scroll">
      <div className="toolbar">
        <strong>▦ {tableDisplayName(table)}</strong>
        <span className="spacer" />
        <button type="button" disabled={loading} onClick={() => void handleExport(false)}>导出表结构 SQL</button>
        <button type="button" disabled={loading} onClick={() => void handleExport(true)}>导出结构与数据 SQL</button>
      </div>

      <h3>字段</h3>
      <table className="data-table">
        <thead>
          <tr>
            <th>字段名</th>
            <th>类型</th>
            <th>允许 NULL</th>
            <th>默认值</th>
            <th>属性</th>
          </tr>
        </thead>
        <tbody>
          {table.columns.map(col => (
            <tr key={col.name}>
              <td className="mono">{col.name}</td>
              <td className="mono">{col.db_type}</td>
              <td>{col.nullable ? '是' : '否'}</td>
              <td className="mono">{col.default_value ?? '—'}</td>
              <td>{[col.primary_key ? '主键' : '', col.auto_generated ? '自动生成' : ''].filter(Boolean).join(' · ') || '—'}</td>
            </tr>
          ))}
        </tbody>
      </table>

      <div className="toolbar" style={{ marginTop: 12 }}>
        <h3 style={{ margin: 0 }}>索引</h3>
        <span className="spacer" />
        <button type="button" disabled={readOnly || loading} onClick={() => { setIndexName(''); setIndexFields([]); setUnique(false); setAdding(true); }}>+ 新增索引</button>
        <button
          type="button"
          disabled={readOnly || loading || !activeIndex || activeIndex.protected}
          onClick={() => {
            if (!activeIndex) return;
            const sql = dropIndexSQL(table, engine, activeIndex);
            if (sql && window.confirm(`删除索引「${activeIndex.name}」？`)) void runIndexDDL(sql);
          }}
        >
          - 删除索引
        </button>
        <button type="button" disabled={loading} onClick={() => void reload()}>刷新索引</button>
      </div>

      <table className="data-table">
        <thead>
          <tr>
            <th>索引名</th>
            <th>类型</th>
            <th>字段 / 定义</th>
          </tr>
        </thead>
        <tbody>
          {indexes.length === 0 ? (
            <tr><td colSpan={3} className="muted center">{loading ? '加载中…' : '暂无索引'}</td></tr>
          ) : indexes.map(idx => (
            <tr
              key={idx.name}
              className={selectedIndex === idx.name ? 'db-row-selected' : undefined}
              onClick={() => setSelectedIndex(idx.name)}
            >
              <td className="mono">{idx.protected ? '🔒 ' : ''}{idx.name}</td>
              <td>{idx.kind}</td>
              <td className="mono">{idx.definition}</td>
            </tr>
          ))}
        </tbody>
      </table>

      {msg && <p className={failed ? 'error' : 'muted'} role={failed ? 'alert' : 'status'}>{msg}</p>}

      {adding && (
        <ModalScrim dismissible={!loading} onClose={() => setAdding(false)}>
          <section className="dialog" role="dialog" aria-label="新增索引">
            <div className="dialog-heading">
              <h2>新增索引 · {tableDisplayName(table)}</h2>
              <button type="button" onClick={() => setAdding(false)}>取消</button>
            </div>
            <label>索引名<input value={indexName} onChange={e => setIndexName(e.target.value)} placeholder="idx_column_name" /></label>
            <label className="check"><input type="checkbox" checked={unique} onChange={e => setUnique(e.target.checked)} />唯一索引</label>
            <div className="db-insert-fields">
              <small className="muted">选择索引字段（按勾选顺序）：</small>
              {table.columns.map(col => {
                const picked = indexFields.includes(col.name);
                return (
                  <label className="check" key={col.name}>
                    <input
                      type="checkbox"
                      checked={picked}
                      onChange={e => setIndexFields(prev => e.target.checked ? [...prev, col.name] : prev.filter(n => n !== col.name))}
                    />
                    <span className="mono">{col.name}</span>
                  </label>
                );
              })}
            </div>
            <div className="dialog-actions">
              <button type="button" onClick={() => setAdding(false)}>取消</button>
              <button
                type="button"
                className="primary"
                disabled={readOnly || !createIndexSQL(table, engine, indexName, indexFields, unique)}
                onClick={() => {
                  const sql = createIndexSQL(table, engine, indexName, indexFields, unique);
                  if (!sql) return;
                  setAdding(false);
                  void runIndexDDL(sql);
                }}
              >
                创建索引
              </button>
            </div>
          </section>
        </ModalScrim>
      )}
    </div>
  );
}

export function DatabaseRelationshipView({
  connectionId,
  databaseName,
  engine,
  tables,
  timeoutMs,
  onOpenTable,
}: {
  connectionId: string;
  databaseName: string;
  engine: string;
  tables: TableSchema[];
  timeoutMs: number;
  onOpenTable: (table: TableSchema) => void;
}) {
  const [links, setLinks] = useState<[string, string, string, string][]>([]);
  const [selected, setSelected] = useState('');
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError('');
    void request<QueryResult>('database.query', {
      id: connectionId,
      database_name: databaseName,
      input: { sql: relationshipsSQL(engine), read_only: true, timeout_ms: timeoutMs },
    })
      .then(res => {
        if (cancelled) return;
        const parsed: [string, string, string, string][] = [];
        for (const row of res.rows || []) {
          const vals = row.filter((v): v is string => v !== null);
          if (vals.length === 6) {
            parsed.push([`${vals[4]}.${vals[0]}`, vals[1], `${vals[5]}.${vals[2]}`, vals[3]]);
          } else if (vals.length === 4) {
            parsed.push([vals[0], vals[1], vals[2], vals[3]]);
          }
        }
        setLinks(parsed);
      })
      .catch(err => {
        if (!cancelled) setError(message(err));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => { cancelled = true; };
  }, [connectionId, databaseName, engine, tables]);

  const cardWidth = 224;
  const stepX = 286;
  const headerH = 30;
  const rowH = 24;

  const layout = useMemo(() => {
    const origins = new Map<string, { x: number; y: number }>();
    let y = 28;
    let tallest = 0;
    tables.forEach((table, i) => {
      if (i > 0 && i % 3 === 0) {
        y += tallest + 48;
        tallest = 0;
      }
      const key = tableKey(table);
      origins.set(key, { x: 28 + (i % 3) * stepX, y });
      tallest = Math.max(tallest, headerH + table.columns.length * rowH);
    });
    const maxY = tables.reduce((acc, t) => Math.max(acc, (origins.get(tableKey(t))?.y ?? 0) + headerH + t.columns.length * rowH), 120);
    const width = Math.max(cardWidth + 56, Math.min(3, Math.max(1, tables.length)) * stepX + 16);
    return { origins, width, height: maxY + 36 };
  }, [tables]);

  function fieldPoint(tName: string, colName: string): { x: number; y: number } | null {
    const table = tables.find(t => tableKey(t) === tName || t.name === tName);
    if (!table) return null;
    const origin = layout.origins.get(tableKey(table));
    if (!origin) return null;
    const idx = table.columns.findIndex(c => c.name === colName);
    if (idx < 0) return null;
    return { x: origin.x, y: origin.y + headerH + (idx + 0.5) * rowH };
  }

  const selectedTable = tables.find(t => tableKey(t) === selected);

  return (
    <div className="db-er-wrap">
      <div className="toolbar">
        <strong>数据库关系图</strong>
        <span className="spacer" />
        <select aria-label="定位表" value={selected} onChange={e => setSelected(e.target.value)}>
          <option value="">选择表…</option>
          {tables.map(t => <option key={tableKey(t)} value={tableKey(t)}>{tableDisplayName(t)}</option>)}
        </select>
        <button type="button" disabled={!selectedTable} onClick={() => selectedTable && onOpenTable(selectedTable)}>打开表数据</button>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
      <div className="scroll db-er-scroll">
        <div className="db-er-canvas" style={{ width: layout.width, height: layout.height }}>
          <svg width={layout.width} height={layout.height} className="db-er-svg" aria-label="外键关系连线">
            {links.map(([fromTable, fromCol, toTable, toCol], i) => {
              const from = fieldPoint(fromTable, fromCol);
              const to = fieldPoint(toTable, toCol);
              if (!from || !to) return null;
              let sx = from.x;
              let ex = to.x + cardWidth;
              let d = '';
              if (Math.abs(to.x - from.x) === stepX && Math.abs(to.y - from.y) < 400) {
                if (to.x > from.x) {
                  sx = from.x + cardWidth;
                  ex = to.x;
                }
                const mid = (sx + ex) / 2;
                d = `M ${sx} ${from.y} L ${mid} ${from.y} L ${mid} ${to.y} L ${ex} ${to.y}`;
              } else {
                const gutter = Math.min(from.y, to.y) - 24;
                d = `M ${sx} ${from.y} L ${sx - 12} ${from.y} L ${sx - 12} ${gutter} L ${ex + 12} ${gutter} L ${ex + 12} ${to.y} L ${ex} ${to.y}`;
              }
              const active = selected && (selected === fromTable || selected === toTable);
              return (
                <g key={`${fromTable}.${fromCol}-${toTable}.${toCol}-${i}`}>
                  <path d={d} fill="none" stroke={active ? 'var(--accent)' : 'var(--text-tertiary)'} strokeWidth={active ? 2 : 1.2} />
                  <circle cx={ex} cy={to.y} r={3} fill={active ? 'var(--accent)' : 'var(--text-tertiary)'} />
                </g>
              );
            })}
          </svg>
          {tables.map(table => {
            const key = tableKey(table);
            const origin = layout.origins.get(key) || { x: 28, y: 28 };
            const isSelected = selected === key;
            return (
              <div
                key={key}
                className={`db-er-card ${isSelected ? 'selected' : ''}`}
                style={{ left: origin.x, top: origin.y, width: cardWidth }}
                onClick={() => setSelected(key)}
                onDoubleClick={() => onOpenTable(table)}
              >
                <div className="db-er-card-head">▦ {tableDisplayName(table)}</div>
                {table.columns.map(col => {
                  const isFk = links.some(([src, srcCol]) => (src === key || src === table.name) && srcCol === col.name);
                  return (
                    <div className="db-er-row" key={col.name}>
                      <em>{col.primary_key ? 'PK' : isFk ? 'FK' : ''}</em>
                      <span>{col.name}</span>
                      <small>{col.db_type}</small>
                    </div>
                  );
                })}
              </div>
            );
          })}
        </div>
      </div>
      <div className="toolbar db-er-footer">
        <small className="muted">{tables.length} 张表 · {loading ? '加载关系中…' : error ? '关系读取失败' : links.length ? `${links.length} 条外键关联` : '未声明库内外键'}</small>
        <span className="spacer" />
        <small className="muted">PK 主键　FK 外键　双击表卡片打开数据</small>
      </div>
    </div>
  );
}
