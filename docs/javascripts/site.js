/*
 * SPDX-FileCopyrightText: 2026 Arne K.
 * SPDX-License-Identifier: EUPL-1.2
 *
 * Every picture exists for dark and for light. In the page all of them are marked lazy, because a
 * hidden lazy picture is never loaded. This loads all pictures of the shown theme at once, also
 * those further down, and those of the other theme when somebody switches.
 */
(() => {
  "use strict";
  const load = () => {
    const hidden = document.body.dataset.mdColorScheme === "default" ? ".only-dark" : ".only-light";
    document.querySelectorAll("img[loading=lazy]").forEach((image) => {
      if (!image.closest(hidden)) image.loading = "eager";
    });
  };
  load();
  new MutationObserver(load).observe(document.body, { attributeFilter: ["data-md-color-scheme"] });
})();
