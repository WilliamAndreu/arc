# Native component inventory

Arc uses these catalogs as references for a native Rust interface. The inventory maps documented components to Arc workflows. Validate visual states and native accessibility against the linked examples during implementation.

Every implemented component shares Arc's typography, spacing, focus, and semantic colors. Check hover, focus, pressed, selected, disabled, loading, empty, and error states where applicable.

## Desktop controls

Visible focus, keyboard equivalents, disabled and pressed states.

| Component | Reference |
| --- | --- |
| button | [Affect UI](https://www.affectui.com/components/button) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/button) |
| button-group | [shadcn/ui](https://ui.shadcn.com/docs/components/base/button-group) |
| checkbox | [Affect UI](https://www.affectui.com/components/checkbox) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/checkbox) |
| icon-button | [Affect UI](https://www.affectui.com/components/icon-button) |
| kbd | [Affect UI](https://www.affectui.com/components/kbd) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/kbd) |
| radio-group | [shadcn/ui](https://ui.shadcn.com/docs/components/base/radio-group) |
| segmented-control | [Affect UI](https://www.affectui.com/components/segmented-control) |
| slider | [shadcn/ui](https://ui.shadcn.com/docs/components/base/slider) |
| switch | [Affect UI](https://www.affectui.com/components/switch) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/switch) |
| toggle | [shadcn/ui](https://ui.shadcn.com/docs/components/base/toggle) |
| toggle-group | [Affect UI](https://www.affectui.com/components/toggle-group) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/toggle-group) |
| tooltip | [Affect UI](https://www.affectui.com/components/tooltip) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/tooltip) |
| typography | [shadcn/ui](https://ui.shadcn.com/docs/components/base/typography) |

## Workspace navigation

Arrow navigation within menus and trees, restore focus on dismissal, and support keyboard pane resizing.

| Component | Reference |
| --- | --- |
| breadcrumb | [Affect UI](https://www.affectui.com/components/breadcrumb) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/breadcrumb) |
| command | [shadcn/ui](https://ui.shadcn.com/docs/components/base/command) |
| context-menu | [Affect UI](https://www.affectui.com/components/context-menu) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/context-menu) |
| dropdown-menu | [Affect UI](https://www.affectui.com/components/dropdown-menu) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/dropdown-menu) |
| file-tree | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/file-tree) |
| menubar | [shadcn/ui](https://ui.shadcn.com/docs/components/base/menubar) |
| navigation-menu | [shadcn/ui](https://ui.shadcn.com/docs/components/base/navigation-menu) |
| popover | [Affect UI](https://www.affectui.com/components/popover) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/popover) |
| resizable | [Affect UI](https://www.affectui.com/components/resizable) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/resizable) |
| scroll-area | [Affect UI](https://www.affectui.com/components/scroll-area) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/scroll-area) |
| separator | [Affect UI](https://www.affectui.com/components/separator) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/separator) |
| sheet | [shadcn/ui](https://ui.shadcn.com/docs/components/base/sheet) |
| sidebar | [shadcn/ui](https://ui.shadcn.com/docs/components/base/sidebar) |
| tabs | [shadcn/ui](https://ui.shadcn.com/docs/components/base/tabs) |
| tree-view | [Affect UI](https://www.affectui.com/components/tree-view) |

## Forms and filters

Associate labels and errors with controls. Verify IME, focus order, and keyboard selection.

| Component | Reference |
| --- | --- |
| calendar | [shadcn/ui](https://ui.shadcn.com/docs/components/base/calendar) |
| combobox | [shadcn/ui](https://ui.shadcn.com/docs/components/base/combobox) |
| date-picker | [Affect UI](https://www.affectui.com/components/date-picker) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/date-picker) |
| field | [shadcn/ui](https://ui.shadcn.com/docs/components/base/field) |
| filter-menu | [Affect UI](https://www.affectui.com/components/filter-menu) |
| form-field | [Affect UI](https://www.affectui.com/components/form-field) |
| input | [shadcn/ui](https://ui.shadcn.com/docs/components/base/input) |
| input-group | [shadcn/ui](https://ui.shadcn.com/docs/components/base/input-group) |
| label | [shadcn/ui](https://ui.shadcn.com/docs/components/base/label) |
| native-select | [shadcn/ui](https://ui.shadcn.com/docs/components/base/native-select) |
| number-input | [Affect UI](https://www.affectui.com/components/number-input) |
| select | [Affect UI](https://www.affectui.com/components/select) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/select) |
| tag-input | [Affect UI](https://www.affectui.com/components/tag-input) |
| text-area | [Affect UI](https://www.affectui.com/components/text-area) |
| text-field | [Affect UI](https://www.affectui.com/components/text-field) |
| textarea | [shadcn/ui](https://ui.shadcn.com/docs/components/base/textarea) |

## Dialogs and feedback

Restore focus from modal dialogs. Announce status changes and preserve an accessible reduced-motion state.

| Component | Reference |
| --- | --- |
| accordion | [shadcn/ui](https://ui.shadcn.com/docs/components/base/accordion) |
| alert | [shadcn/ui](https://ui.shadcn.com/docs/components/base/alert) |
| alert-dialog | [shadcn/ui](https://ui.shadcn.com/docs/components/base/alert-dialog) |
| collapsible | [shadcn/ui](https://ui.shadcn.com/docs/components/base/collapsible) |
| dialog | [Affect UI](https://www.affectui.com/components/dialog) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/dialog) |
| drawer | [shadcn/ui](https://ui.shadcn.com/docs/components/base/drawer) |
| empty | [shadcn/ui](https://ui.shadcn.com/docs/components/base/empty) |
| empty-state | [Affect UI](https://www.affectui.com/components/empty-state) |
| hover-card | [Affect UI](https://www.affectui.com/components/hover-card) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/hover-card) |
| notification-stack | [Affect UI](https://www.affectui.com/components/notification-stack) |
| progress | [shadcn/ui](https://ui.shadcn.com/docs/components/base/progress) |
| progress-tracker | [Affect UI](https://www.affectui.com/components/progress-tracker) |
| skeleton | [Affect UI](https://www.affectui.com/components/skeleton) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/skeleton) |
| spinner | [Affect UI](https://www.affectui.com/components/spinner) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/spinner) |
| toast | [shadcn/ui](https://ui.shadcn.com/docs/components/base/toast) |

## Review and Home

Preserve row identity when filtering. Provide text for chart values and links to source events and diff locations.

| Component | Reference |
| --- | --- |
| avatar | [Affect UI](https://www.affectui.com/components/avatar) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/avatar) |
| badge | [Affect UI](https://www.affectui.com/components/badge) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/badge) |
| card | [Affect UI](https://www.affectui.com/components/card) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/card) |
| change-summary | [Affect UI](https://www.affectui.com/components/change-summary) |
| chart | [shadcn/ui](https://ui.shadcn.com/docs/components/base/chart) |
| code-block | [Affect UI](https://www.affectui.com/components/code-block) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/code-block) |
| comment-thread | [Affect UI](https://www.affectui.com/components/comment-thread) |
| data-table | [shadcn/ui](https://ui.shadcn.com/docs/components/base/data-table) |
| item | [shadcn/ui](https://ui.shadcn.com/docs/components/base/item) |
| marker | [shadcn/ui](https://ui.shadcn.com/docs/components/base/marker) |
| pagination | [Affect UI](https://www.affectui.com/components/pagination) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/pagination) |
| table | [shadcn/ui](https://ui.shadcn.com/docs/components/base/table) |

## Assistant observability

Expose confirmed provider events, mark missing information explicitly, and keep approval actions keyboard accessible.

| Component | Reference |
| --- | --- |
| attachment | [shadcn/ui](https://ui.shadcn.com/docs/components/base/attachment) |
| bubble | [shadcn/ui](https://ui.shadcn.com/docs/components/base/bubble) |
| chat | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/chat) |
| checkpoint | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/checkpoint) |
| confirmation | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/confirmation) |
| context | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/context) |
| decision-inbox | [Affect UI](https://www.affectui.com/components/decision-inbox) |
| inline-citation | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/inline-citation) |
| message | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/message) · [shadcn/ui](https://ui.shadcn.com/docs/components/base/message) |
| message-actions | [Affect UI](https://www.affectui.com/components/message-actions) |
| message-scroller | [shadcn/ui](https://ui.shadcn.com/docs/components/base/message-scroller) |
| model-selector | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/model-selector) |
| plan | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/plan) |
| prompt-input | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/prompt-input) |
| queue | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/queue) |
| sources | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/sources) |
| stack-trace | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/stack-trace) |
| subagent | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/subagent) |
| task | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/task) |
| terminal | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/terminal) |
| test-results | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/test-results) |
| thinking-loader | [Affect UI](https://www.affectui.com/components/thinking-loader) |
| tool | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/tool) |
| tool-call-card | [Affect UI](https://www.affectui.com/components/tool-call-card) |
| trace | [shadcn/ui](https://ui.shadcn.com/docs/components/base/trace) |

## Deferred

Record a specific workflow need before implementation.

| Component | Reference |
| --- | --- |
| aspect-ratio | [shadcn/ui](https://ui.shadcn.com/docs/components/base/aspect-ratio) |
| carousel | [shadcn/ui](https://ui.shadcn.com/docs/components/base/carousel) |
| color-picker | [Affect UI](https://www.affectui.com/components/color-picker) |
| direction | [shadcn/ui](https://ui.shadcn.com/docs/components/base/direction) |
| email-draft | [Affect UI](https://www.affectui.com/components/email-draft) |
| input-otp | [shadcn/ui](https://ui.shadcn.com/docs/components/base/input-otp) |
| otp-input | [Affect UI](https://www.affectui.com/components/otp-input) |
| profile-menu | [Affect UI](https://www.affectui.com/components/profile-menu) |
| questionnaire | [shadcn/ui](https://ui.shadcn.com/docs/components/base/questionnaire) |
| rating | [Affect UI](https://www.affectui.com/components/rating) |
| reaction-bar | [Affect UI](https://www.affectui.com/components/reaction-bar) |
| smart-recommendation | [Affect UI](https://www.affectui.com/components/smart-recommendation) |
| suggestion | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/suggestion) |
| time-picker | [Affect UI](https://www.affectui.com/components/time-picker) |
| tips-panel | [Affect UI](https://www.affectui.com/components/tips-panel) |

## Restricted to observable summaries

Use only provider-exposed summaries and recorded execution evidence.

| Component | Reference |
| --- | --- |
| chain-of-thought | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/chain-of-thought) |
| reasoning | [shadcn/ui](https://ui.shadcn.com/docs/ai-elements/base/reasoning) |

Affect UI marketing blocks, illustrations, and motion demos are outside the component inventory. The first prototype tests native controls, editing, diff review, and terminal input.
