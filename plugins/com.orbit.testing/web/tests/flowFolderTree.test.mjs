import assert from 'node:assert/strict';
import test from 'node:test';
import {
  buildFlowFolderTree,
  collectProjectFlowFolders,
  normalizeFolderPath,
} from '../src/types.ts';

function makeFlow(id, name, folder = '', description = '') {
  return {
    id,
    name,
    folder,
    description,
    defaultEgressServerId: null,
    inputs: [],
    nodes: [],
    edges: [],
  };
}

test('buildFlowFolderTree supports multi-level nesting, root flows, and explicit empty folders', () => {
  const flows = [
    makeFlow('f-root', '总控主流程', ''),
    makeFlow('f-a', '流程 A', '1级目录/2级目录/3级目录'),
    makeFlow('f-b', '流程 B', '1级目录 / 2级目录'),
  ];
  const explicitFolders = ['归档/旧版'];

  const built = buildFlowFolderTree(flows, explicitFolders, '');
  assert.equal(built.totalMatched, 3);
  assert.deepEqual(
    built.rootFlows.map((f) => f.id),
    ['f-root'],
  );
  assert.deepEqual(
    built.folders.map((n) => n.name),
    ['1级目录', '归档'],
  );

  const level1 = built.folders[0];
  assert.equal(level1.depth, 0);
  assert.deepEqual(level1.allFlowIds, ['f-b', 'f-a']);
  const level2 = level1.children[0];
  assert.equal(level2.path, '1级目录/2级目录');
  assert.equal(level2.depth, 1);
  assert.deepEqual(
    level2.flows.map((f) => f.id),
    ['f-b'],
  );
  const level3 = level2.children[0];
  assert.equal(level3.path, '1级目录/2级目录/3级目录');
  assert.equal(level3.depth, 2);
  assert.deepEqual(level3.allFlowIds, ['f-a']);

  const archive = built.folders[1];
  assert.equal(archive.children[0].path, '归档/旧版');
  assert.deepEqual(archive.allFlowIds, []);
});

test('buildFlowFolderTree preserves flow order within a folder', () => {
  const flows = [
    makeFlow('f-3', '第三步', '验收'),
    makeFlow('f-1', '第一步', '验收'),
    makeFlow('f-2', '第二步', '验收'),
  ];
  const built = buildFlowFolderTree(flows, [], '');
  assert.deepEqual(
    built.folders[0].flows.map((f) => f.id),
    ['f-3', 'f-1', 'f-2'],
  );
  assert.deepEqual(built.folders[0].allFlowIds, ['f-3', 'f-1', 'f-2']);
});

test('buildFlowFolderTree filters flows by name, description, and folder path', () => {
  const flows = [
    makeFlow('f-1', '建链流程', 'BaaS/部署', 'K8S 部署'),
    makeFlow('f-2', '监控告警', 'BaaS/运维', '告警规则'),
    makeFlow('f-3', '清理脚本', '其他'),
  ];
  const byName = buildFlowFolderTree(flows, ['空目录'], '告警');
  assert.equal(byName.totalMatched, 1);
  assert.deepEqual(byName.folders.map((f) => f.path), ['BaaS']);
  assert.deepEqual(byName.folders[0].allFlowIds, ['f-2']);

  const byDesc = buildFlowFolderTree(flows, [], 'k8s');
  assert.equal(byDesc.totalMatched, 1);
  assert.deepEqual(byDesc.folders[0].allFlowIds, ['f-1']);

  const byFolder = buildFlowFolderTree(flows, ['专项归档'], '归档');
  assert.equal(byFolder.totalMatched, 0);
  assert.deepEqual(byFolder.folders.map((f) => f.path), ['专项归档']);
});

test('collectProjectFlowFolders merges and expands prefixes cleanly', () => {
  assert.equal(normalizeFolderPath(' /一级 / 二级/ '), '一级/二级');
  const folders = collectProjectFlowFolders({
    flowFolders: [' /归档/旧版 '],
    flows: [
      makeFlow('f1', 'a', 'BaaS/普通用户/子流程'),
      makeFlow('f2', 'b', ''),
    ],
  });
  assert.deepEqual(folders, ['归档', '归档/旧版', 'BaaS', 'BaaS/普通用户', 'BaaS/普通用户/子流程']);
});
