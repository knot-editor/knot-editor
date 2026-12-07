# gpui-components usage

`gpui-pre` is the base framework (`App`, elements, windows).
Everything below comes from `gpui-component` / `gpui-kit-assets` on top of it.

- Leaf widgets: `tooltip::Tooltip`, `menu::{PopupMenu, PopupMenuItem}`, `button::Button`, `checkbox::Checkbox` (`src/app/tree_view.rs`, `src/app/context_menu.rs`, `src/app/view_controls.rs`, `src/app/product/*`, `src/app/editor/*`, `src/app/picker.rs`).
- Widget traits: `Disableable`, `Sizable`, `ButtonVariants`, `ElementExt`.
- Icons: `Icon`, `IconName` / `IconNamed`, backed by `gpui_kit_assets::AllAssets` (`src/app/icons.rs`, `src/app/mod.rs`).
- Theming: `Theme` / `ThemeColor` / `ThemeMode`, `gpui_component::init`, `Theme::change` / `update`, mapped from the Knot theme in `src/app/components.rs`.
