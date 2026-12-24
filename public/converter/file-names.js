(function () {
  'use strict';
  const displaySuffix = /_(?:transkun|lazymidi)(?=(?:_\d+)?(?:_sheets|_hands)?(?:\.(?:mid|midi|txt))?$)/i;
  const downloadSuffix = /_transkun(?=(?:_\d+)?(?:_sheets|_hands)?(?:\.(?:mid|midi|txt))?$)/i;
  window.ConverterNames = {
    display: name => name.replace(displaySuffix, ''),
    download: name => name.replace(downloadSuffix, '_lazymidi'),
  };
})();
