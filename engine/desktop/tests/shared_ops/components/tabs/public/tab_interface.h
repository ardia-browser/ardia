#pragma once
namespace content { class WebContents; }
namespace tabs {
class TabInterface {
 public:
  explicit TabInterface(content::WebContents* contents) : contents_(contents) {}
  content::WebContents* GetContents() const { return contents_; }

 private:
  content::WebContents* contents_;
};
}
