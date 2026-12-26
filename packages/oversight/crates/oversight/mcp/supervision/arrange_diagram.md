---
title: Arrange the diagram
description: Change how the diagram of the UI is arranged, keeping what nobody asked to change
arguments:
  - name: goal
    description: How it should be (for example, the layer of data on the right, in a column)
    required: true
  - name: view
    description: The view of the diagram
    default: layers
tools: [layout_get, layout_put, topology_get]
---
Arrange the view `{{view}}` of the diagram: {{goal}}

1. `layout_get` of the view: keep that text, it is the way back.
2. `topology_get`: the ids of the layers and of the nodes.
3. Change only what was asked. In `grid`, each layer has `x` and `w` in 12 columns, `y` and `h` in rows (`h` only for another
   height) and `direction` (`horizontal` or `vertical`); two layers don't overlap.
4. `layout_put` with the **whole** layout, what didn't change included.
5. `layout_get` again, to check it.

It is the diagram of everyone: say what you changed, and that you can put the previous one back.
