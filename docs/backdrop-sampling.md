# Sampling the backdrop of a scene item

A custom input can draw an effect underneath its normal foreground. OBS calls
the effect separately at each placement, after earlier layers and before the
foreground. Use the normal video_render callback for the foreground, including
on hosts that lack this extension. No additional scene items are needed.

## Registration

Register once on the source's procedure handler during creation. The global
procedure enables dispatch on that input. Call it with enabled set to false
to stop requesting snapshots. Disabling takes effect on subsequent draws and
does not cancel a callback already in progress.

```c
static void draw_backdrop(void *data, calldata_t *args);

static bool enable_backdrop(obs_source_t *source, void *data)
{
    proc_handler_add(obs_source_get_proc_handler(source),
        "void obs_rust_draw_backdrop_v1(ptr texture, ptr transform, "
        "float crop_x, float crop_y, int width, int height, "
        "int item_width, int item_height)",
        draw_backdrop, data);
    calldata_t args = {0};
    calldata_set_ptr(&args, "source", source);
    calldata_set_bool(&args, "enabled", true);
    bool supported = proc_handler_call(obs_get_proc_handler(),
        "obs_rust_enable_backdrop_v1", &args);
    calldata_free(&args);
    return supported;
}
```

A false return indicates an older host. A true return does not guarantee a
callback on every draw. Register only on your own live input. The handler and
callback data must remain valid throughout its rendering lifetime.

## Drawing

The callback runs synchronously under the scene video lock. The current draw
matrix already positions the cropped item. Draw only the desired region and
clip the effect to the visible foreground. Keep the mask and foreground in
your input if you need their alpha.

| Argument | Meaning |
| --- | --- |
| texture | Borrowed read-only gs_texture_t pointer, BGRA sRGB snapshot of the parent canvas |
| transform | Borrowed const struct matrix4 pointer mapping cropped local pixels to canvas pixels |
| crop_x, crop_y | Left and top offsets in original input pixels, including bounds crop |
| width, height | Canvas texture dimensions in pixels |
| item_width, item_height | Visible local dimensions after cropping and before the draw transform |

For a pixel in the original input subtract the crop offsets, transform the
point with the supplied matrix and divide its x and y by width and height
to obtain normalized UVs. For a point already in cropped coordinates skip
the subtraction. Use pixel centers. For example, (20.5, 10.5) after a
10-pixel left crop, 2× scale, clockwise quarter turn around the cropped
origin and translation to (800, 200) lands at (779, 221).

Never retain, destroy or write to the borrowed resources. Do not recurse
into the scene, change sources or switch render targets. End all effect
passes and restore graphics state you modify before returning. The texture
can be overwritten by the very next placement.

## Scope and cost

Version 1 supports normal SDR input overlays drawn into the full BGRA canvas.
Standalone source previews, isolated nested targets, grouped children,
item transitions, other blend modes and HDR fall back to the foreground.
An ordinary filter attached to a source does not receive this callback.
Filters on the foreground do not process the backdrop effect.

A requesting placement costs one copy of the canvas texture, with no
shader pass or render target switch. Scratch storage is
allocated lazily and reused across placements until the video mix is freed.
Disable requests while the effect is inactive. Ordinary inputs request no
copies or additional render passes.
