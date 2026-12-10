var SharePage = function() {};

SharePage.prototype = {
  run: function(parameters) {
    parameters.completionFunction({ url: document.URL.slice(0, 8192), title: document.title.slice(0, 2048) });
  },
  finalize: function(parameters) {}
};

var ExtensionPreprocessingJS = new SharePage();
