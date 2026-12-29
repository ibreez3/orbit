import assert from 'node:assert/strict';
import test from 'node:test';
import { applyNodeChanges } from '@xyflow/react';
import { adoptUserNodes, nodeHasDimensions } from '@xyflow/system';
import {
  extractCommittedNodeChanges,
  layoutParallelGroups,
  reconcileRfNodes,
} from '../src/flowCanvasNodes.ts';

function makeCallbacks() {
  return {
    onOpenImport: () => {},
    onAddChild: () => {},
    onRunSingle: () => {},
    onResumeFrom: () => {},
  };
}

function makePolling() {
  return {
    enabled: false,
    intervalMs: 2000,
    maxAttempts: 20,
    maxDurationMs: 120000,
    untilAssertions: [],
    failFastAssertions: [],
  };
}

function makeFlow(id, nodes) {
  return {
    id,
    name: `Flow ${id}`,
    defaultEgressServerId: null,
    cookieJarEnabled: true,
    nodes,
    edges: [],
  };
}

function makeApiNode(id, x, y, parentId = null) {
  return {
    id,
    key: id,
    parentId,
    kind: 'api_step',
    title: `Node ${id}`,
    position: { x, y },
    width: parentId ? 244 : 250,
    height: parentId ? 100 : 108,
    refRequestId: null,
    request: {
      id: `req-${id}`,
      name: `Req ${id}`,
      folder: '',
      method: 'GET',
      url: 'https://example.com/api',
      params: [],
      headers: [],
      bodyMode: 'none',
      bodyText: '',
      formFields: [],
      auth: { mode: 'none' },
      preScript: '',
      postScript: '',
      assertions: [],
      extractors: [],
      egressServerId: null,
      timeoutMs: 15000,
    },
    polling: makePolling(),
  };
}

function makeGroupNode(id, x, y) {
  return {
    id,
    key: id,
    parentId: null,
    kind: 'parallel_group',
    title: `Group ${id}`,
    position: { x, y },
    width: 276,
    height: 188,
    maxConcurrency: 5,
    failurePolicy: 'fail_fast',
    polling: makePolling(),
  };
}

function seedMeasuredAndHandleBounds(nodeLookup, parentLookup, rfNodes) {
  const res = adoptUserNodes(rfNodes, nodeLookup, parentLookup, { checkEquality: true });
  for (const [id, internal] of nodeLookup) {
    internal.internals.handleBounds = {
      source: [{ id: 'pass', nodeId: id, type: 'source', x: 100, y: 40, width: 10, height: 10, position: 'right' }],
      target: [{ id: null, nodeId: id, type: 'target', x: 0, y: 40, width: 10, height: 10, position: 'left' }],
    };
  }
  return res;
}

test('initial measurement populates measured and preserves handleBounds across adoptUserNodes', () => {
  const callbacks = makeCallbacks();
  const flow = makeFlow('f1', [makeApiNode('n1', 100, 100), makeApiNode('n2', 420, 100)]);
  let rfNodes = reconcileRfNodes([], {
    flow,
    projectFlows: [flow],
    projectRequests: [],
    webhookChannels: [],
    selectedNodeId: null,
    dropTargetGroupId: null,
    callbacks,
  });

  const nodeLookup = new Map();
  const parentLookup = new Map();
  seedMeasuredAndHandleBounds(nodeLookup, parentLookup, rfNodes);

  const dimChanges = [
    { id: 'n1', type: 'dimensions', dimensions: { width: 250, height: 108 } },
    { id: 'n2', type: 'dimensions', dimensions: { width: 250, height: 108 } },
  ];
  rfNodes = applyNodeChanges(dimChanges, rfNodes);
  assert.deepEqual(rfNodes[0].measured, { width: 250, height: 108 });
  assert.deepEqual(rfNodes[1].measured, { width: 250, height: 108 });

  const adopted = adoptUserNodes(rfNodes, nodeLookup, parentLookup, { checkEquality: true });
  assert.equal(adopted.nodesInitialized, true);
  for (const internal of nodeLookup.values()) {
    assert.equal(nodeHasDimensions(internal), true);
    assert.ok(internal.internals.handleBounds);
  }
});

test('5 consecutive drag frames keep nodesInitialized, handleBounds, and idle node references intact', () => {
  const callbacks = makeCallbacks();
  const flow = makeFlow('f1', [makeApiNode('n1', 100, 100), makeApiNode('n2', 420, 100)]);
  let rfNodes = reconcileRfNodes([], {
    flow,
    projectFlows: [flow],
    projectRequests: [],
    webhookChannels: [],
    selectedNodeId: 'n1',
    dropTargetGroupId: null,
    callbacks,
  });

  rfNodes = applyNodeChanges(
    [
      { id: 'n1', type: 'dimensions', dimensions: { width: 250, height: 108 } },
      { id: 'n2', type: 'dimensions', dimensions: { width: 250, height: 108 } },
    ],
    rfNodes,
  );
  const idleRefBefore = rfNodes.find((n) => n.id === 'n2');

  const nodeLookup = new Map();
  const parentLookup = new Map();
  seedMeasuredAndHandleBounds(nodeLookup, parentLookup, rfNodes);

  for (let frame = 1; frame <= 5; frame += 1) {
    const dragChanges = [
      { id: 'n1', type: 'position', position: { x: 100 + frame * 20, y: 100 + frame * 10 }, dragging: true },
    ];
    rfNodes = applyNodeChanges(dragChanges, rfNodes);
    const committed = extractCommittedNodeChanges(dragChanges, rfNodes);
    assert.equal(committed.positions.size, 0);
    assert.equal(committed.removals.length, 0);

    const adopted = adoptUserNodes(rfNodes, nodeLookup, parentLookup, { checkEquality: true });
    assert.equal(adopted.nodesInitialized, true);
    assert.equal(rfNodes.find((n) => n.id === 'n2'), idleRefBefore);
    for (const internal of nodeLookup.values()) {
      assert.equal(nodeHasDimensions(internal), true);
      assert.ok(internal.internals.handleBounds);
    }
  }
});

test('external runSnap update during drag preserves live dragged position, dragging flag, measured and handleBounds', () => {
  const callbacks = makeCallbacks();
  const flow = makeFlow('f1', [makeApiNode('n1', 100, 100), makeApiNode('n2', 420, 100)]);
  let rfNodes = reconcileRfNodes([], {
    flow,
    projectFlows: [flow],
    projectRequests: [],
    webhookChannels: [],
    selectedNodeId: 'n1',
    dropTargetGroupId: null,
    callbacks,
  });

  rfNodes = applyNodeChanges(
    [
      { id: 'n1', type: 'dimensions', dimensions: { width: 250, height: 108 } },
      { id: 'n2', type: 'dimensions', dimensions: { width: 250, height: 108 } },
    ],
    rfNodes,
  );
  const nodeLookup = new Map();
  const parentLookup = new Map();
  seedMeasuredAndHandleBounds(nodeLookup, parentLookup, rfNodes);

  rfNodes = applyNodeChanges(
    [{ id: 'n1', type: 'position', position: { x: 260, y: 195 }, dragging: true }],
    rfNodes,
  );

  const runSnap = {
    runId: 'r1',
    flowId: 'f1',
    status: 'running',
    startedAtMs: 1,
    finishedAtMs: null,
    context: { env: {}, steps: {}, nodes: {}, js: {} },
    nodeStates: {
      n1: {
        nodeId: 'n1',
        key: 'n1',
        status: 'running',
        attempt: 1,
        maxAttempts: 1,
        httpStatus: null,
        durationMs: 0,
        error: null,
        attempts: [],
      },
    },
    edgeStates: {},
  };

  rfNodes = reconcileRfNodes(rfNodes, {
    flow,
    projectFlows: [flow],
    projectRequests: [],
    webhookChannels: [],
    runSnap,
    selectedNodeId: 'n1',
    dropTargetGroupId: null,
    callbacks,
  });

  const n1 = rfNodes.find((n) => n.id === 'n1');
  assert.deepEqual(n1.position, { x: 260, y: 195 });
  assert.equal(n1.dragging, true);
  assert.deepEqual(n1.measured, { width: 250, height: 108 });

  const adopted = adoptUserNodes(rfNodes, nodeLookup, parentLookup, { checkEquality: true });
  assert.equal(adopted.nodesInitialized, true);
  assert.ok(nodeLookup.get('n1').internals.handleBounds);
});

test('drag stop commits final position and subsequent reconcile keeps measured and handleBounds', () => {
  const callbacks = makeCallbacks();
  let flow = makeFlow('f1', [makeApiNode('n1', 100, 100)]);
  let rfNodes = reconcileRfNodes([], {
    flow,
    projectFlows: [flow],
    projectRequests: [],
    webhookChannels: [],
    selectedNodeId: 'n1',
    dropTargetGroupId: null,
    callbacks,
  });

  rfNodes = applyNodeChanges(
    [{ id: 'n1', type: 'dimensions', dimensions: { width: 250, height: 108 } }],
    rfNodes,
  );
  const nodeLookup = new Map();
  const parentLookup = new Map();
  seedMeasuredAndHandleBounds(nodeLookup, parentLookup, rfNodes);

  const stopChanges = [{ id: 'n1', type: 'position', position: { x: 310, y: 220 }, dragging: false }];
  rfNodes = applyNodeChanges(stopChanges, rfNodes);
  const committed = extractCommittedNodeChanges(stopChanges, rfNodes);
  assert.deepEqual(committed.positions.get('n1'), { x: 310, y: 220 });

  flow = {
    ...flow,
    nodes: flow.nodes.map((n) => (n.id === 'n1' ? { ...n, position: committed.positions.get('n1') } : n)),
  };
  rfNodes = reconcileRfNodes(rfNodes, {
    flow,
    projectFlows: [flow],
    projectRequests: [],
    webhookChannels: [],
    selectedNodeId: 'n1',
    dropTargetGroupId: null,
    callbacks,
  });

  const adopted = adoptUserNodes(rfNodes, nodeLookup, parentLookup, { checkEquality: true });
  assert.equal(adopted.nodesInitialized, true);
  assert.deepEqual(rfNodes[0].position, { x: 310, y: 220 });
  assert.deepEqual(rfNodes[0].measured, { width: 250, height: 108 });
  assert.ok(nodeLookup.get('n1').internals.handleBounds);
});

test('parallel group resize preserves measured and avoids cloning unchanged layout', () => {
  const callbacks = makeCallbacks();
  const baseNodes = [
    makeGroupNode('g1', 40, 40),
    makeApiNode('c1', 0, 0, 'g1'),
    makeApiNode('c2', 0, 0, 'g1'),
    makeApiNode('c3', 0, 0, 'g1'),
    makeApiNode('c4', 0, 0, 'g1'),
  ];
  const laidOut = layoutParallelGroups(baseNodes);
  assert.equal(layoutParallelGroups(laidOut), laidOut);

  const flow1 = makeFlow('f1', laidOut);
  let rfNodes = reconcileRfNodes([], {
    flow: flow1,
    projectFlows: [flow1],
    projectRequests: [],
    webhookChannels: [],
    selectedNodeId: null,
    dropTargetGroupId: null,
    callbacks,
  });
  rfNodes = applyNodeChanges(
    rfNodes.map((n) => ({
      id: n.id,
      type: 'dimensions',
      dimensions: { width: n.style.width, height: n.style.height },
    })),
    rfNodes,
  );

  const flow2 = makeFlow('f1', [...laidOut, makeApiNode('c5', 0, 0, 'g1')]);
  rfNodes = reconcileRfNodes(rfNodes, {
    flow: flow2,
    projectFlows: [flow2],
    projectRequests: [],
    webhookChannels: [],
    selectedNodeId: null,
    dropTargetGroupId: null,
    callbacks,
  });

  const group = rfNodes.find((n) => n.id === 'g1');
  assert.ok(group.style.width > 276);
  assert.ok(group.measured);
  assert.equal(rfNodes[0].id, 'g1');
  const c5 = rfNodes.find((n) => n.id === 'c5');
  assert.equal(c5.parentId, 'g1');
});

test('switching flows and removing nodes cleanly updates rfNodes', () => {
  const callbacks = makeCallbacks();
  const flowA = makeFlow('a', [makeApiNode('a1', 10, 10), makeApiNode('a2', 300, 10)]);
  const flowB = makeFlow('b', [makeApiNode('b1', 50, 50)]);

  let rfNodes = reconcileRfNodes([], {
    flow: flowA,
    projectFlows: [flowA, flowB],
    projectRequests: [],
    webhookChannels: [],
    selectedNodeId: null,
    dropTargetGroupId: null,
    callbacks,
  });
  assert.deepEqual(rfNodes.map((n) => n.id), ['a1', 'a2']);

  const removeChanges = [{ id: 'a2', type: 'remove' }];
  rfNodes = applyNodeChanges(removeChanges, rfNodes);
  const committed = extractCommittedNodeChanges(removeChanges, rfNodes);
  assert.deepEqual(committed.removals, ['a2']);
  assert.deepEqual(rfNodes.map((n) => n.id), ['a1']);

  rfNodes = reconcileRfNodes(rfNodes, {
    flow: flowB,
    projectFlows: [flowA, flowB],
    projectRequests: [],
    webhookChannels: [],
    selectedNodeId: null,
    dropTargetGroupId: null,
    callbacks,
  });
  assert.deepEqual(rfNodes.map((n) => n.id), ['b1']);

  rfNodes = reconcileRfNodes(rfNodes, {
    flow: null,
    projectFlows: [flowA, flowB],
    projectRequests: [],
    webhookChannels: [],
    selectedNodeId: null,
    dropTargetGroupId: null,
    callbacks,
  });
  assert.equal(rfNodes.length, 0);
});
