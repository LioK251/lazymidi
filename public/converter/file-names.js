(function () {
  'use strict';
  const displaySuffix = /(?:_(?:transkun|lazymidi))+(?=(?:_\d+)?(?:_sheets|_hands)?(?:_import_[a-f0-9]{12})?\s*(?:\.(?:mid|midi|txt|musicxml|pdf|png|mp4|webm))?$)/i;
  const downloadSuffix = /_transkun(?=(?:_\d+)?(?:_sheets|_hands)?(?:\.(?:mid|midi|txt))?$)/i;
  window.ConverterNames = {
    display: name => name.replace(displaySuffix, ''),
    download: name => name.replace(downloadSuffix, '_lazymidi'),
  };
})();
