(function () {
  "use strict";

  var REGISTER_TOTAL = 29;
  var RAIL_SECTIONS = ["claim", "scope", "phases", "register", "gates", "environment", "limits", "state"];
  var GATE_IDS = [
    "gateClosed",
    "gateFill",
    "gateList",
    "gateTotal",
    "regBody",
    "regEmpty",
    "regSearch"
  ];

  function byId(id) {
    return document.getElementById(id);
  }

  function all(selector, root) {
    return Array.prototype.slice.call((root || document).querySelectorAll(selector));
  }

  /* ---- register filtering ---- */

  function initRegister() {
    var body = byId("regBody");
    var empty = byId("regEmpty");
    var search = byId("regSearch");
    var chips = all(".chip[data-filter]");
    if (!body) {
      return;
    }

    var rows = all("tr", body);
    var activeKind = "all";

    function apply() {
      var term = search ? search.value.trim().toLowerCase() : "";
      var visible = 0;

      rows.forEach(function (row) {
        var kindMatches = activeKind === "all" || row.getAttribute("data-kind") === activeKind;
        var textMatches = term === "" || row.textContent.toLowerCase().indexOf(term) !== -1;
        var show = kindMatches && textMatches;
        row.hidden = !show;
        if (show) {
          visible += 1;
        }
      });

      if (empty) {
        empty.hidden = visible !== 0;
      }
    }

    chips.forEach(function (chip) {
      chip.addEventListener("click", function () {
        chips.forEach(function (other) {
          other.classList.remove("is-on");
          other.setAttribute("aria-pressed", "false");
        });
        chip.classList.add("is-on");
        chip.setAttribute("aria-pressed", "true");
        activeKind = chip.getAttribute("data-filter");
        apply();
      });
      chip.setAttribute("aria-pressed", chip.classList.contains("is-on") ? "true" : "false");
    });

    if (search) {
      search.addEventListener("input", apply);
      search.addEventListener("keydown", function (event) {
        if (event.key === "Escape") {
          search.value = "";
          apply();
        }
      });
    }

    apply();
  }

  /* ---- gate meter ---- */

  function initGates() {
    var list = byId("gateList");
    var closedLabel = byId("gateClosed");
    var totalLabel = byId("gateTotal");
    var fill = byId("gateFill");
    var statusLine = document.querySelector("[data-status-line]");
    if (!list) {
      return;
    }

    var gates = all(".gate", list);
    var total = gates.length;
    var closed = gates.filter(function (gate) {
      return gate.getAttribute("data-state") === "closed";
    }).length;
    var partial = gates.filter(function (gate) {
      return gate.getAttribute("data-state") === "partial";
    }).length;

    gates.forEach(function (gate) {
      var state = gate.getAttribute("data-state") || "open";
      var label = gate.querySelector(".g-state");
      if (label) {
        label.textContent = state === "closed" ? "closed" : state === "partial" ? "partial" : "open";
      }
    });

    if (closedLabel) {
      closedLabel.textContent = String(closed);
    }
    if (totalLabel) {
      totalLabel.textContent = String(total);
    }
    if (fill) {
      var percent = total === 0 ? 0 : (closed / total) * 100;
      fill.style.width = percent.toFixed(2) + "%";
      var track = fill.parentElement;
      if (track) {
        track.setAttribute("aria-valuemax", String(total));
        track.setAttribute("aria-valuenow", String(closed));
      }
    }
    if (statusLine) {
      var text = closed + " / " + total + " gates closed";
      if (partial > 0) {
        text += " · " + partial + " partial";
      }
      statusLine.textContent = text;
    }
  }

  /* ---- register counters ---- */

  function initCounts() {
    var body = byId("regBody");
    if (!body) {
      return;
    }
    var rows = all("tr", body);
    var refusals = rows.filter(function (row) {
      return row.getAttribute("data-kind") === "R";
    }).length;
    var warnings = rows.filter(function (row) {
      return row.getAttribute("data-kind") === "W";
    }).length;

    all("[data-count='refusal']").forEach(function (node) {
      node.textContent = String(refusals);
    });
    all("[data-count='warning']").forEach(function (node) {
      node.textContent = String(warnings);
    });

    if (refusals + warnings !== REGISTER_TOTAL) {
      document.documentElement.setAttribute("data-register-mismatch", "true");
    }
  }

  /* ---- rail highlight ---- */

  function initRail() {
    var links = all("[data-rail]");
    if (!links.length) {
      return;
    }
    var sections = RAIL_SECTIONS.map(function (id) {
      return byId(id);
    }).filter(Boolean);

    if (!("IntersectionObserver" in window)) {
      return;
    }

    var byTarget = {};
    links.forEach(function (link) {
      byTarget[link.getAttribute("data-rail")] = link;
    });

    var observer = new IntersectionObserver(
      function (entries) {
        entries.forEach(function (entry) {
          var link = byTarget[entry.target.id];
          if (!link) {
            return;
          }
          if (entry.isIntersecting) {
            links.forEach(function (other) {
              other.classList.remove("is-current");
              other.removeAttribute("aria-current");
            });
            link.classList.add("is-current");
            link.setAttribute("aria-current", "true");
          }
        });
      },
      { rootMargin: "-30% 0px -55% 0px", threshold: 0 }
    );

    sections.forEach(function (section) {
      observer.observe(section);
    });
  }

  /* ---- boot ---- */

  function boot() {
    var missing = GATE_IDS.filter(function (id) {
      return byId(id) === null;
    });
    initCounts();
    initRegister();
    initGates();
    initRail();
    if (missing.length) {
      document.documentElement.setAttribute("data-missing-nodes", missing.join(","));
    }
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", boot);
  } else {
    boot();
  }
})();
